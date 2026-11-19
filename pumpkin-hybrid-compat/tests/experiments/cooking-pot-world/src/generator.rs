use pumpkin_core::{
    block::entities::{BlockEntity, DynamicBlockEntityRegistration},
    world::{BlockFlags, World},
};
use pumpkin_data::{
    Block, BlockStateId,
    block_registry::{
        BlockDrops, BlockRegistration, PropertyDefinition, PropertyKind, ShapeDefinition,
    },
    data_component_impl::CookingFuelImpl,
    item::Item,
    item_registry::ItemRegistration,
    item_stack::ItemStack,
};
use pumpkin_hybrid_compat::{
    Result,
    aot::{GeneratorFuel, PreparedSolidFuel, prepare_solid_fuel},
};
use pumpkin_nbt::NbtCompound;
use pumpkin_util::math::position::BlockPos;
use std::{
    path::Path,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

pub(super) const ID: &str = "techreborn:solid_fuel_generator";
pub(super) const CAPACITY: i64 = 10_000;
const GENERATION: i32 = 10;
const COAL: BlockPos = BlockPos::new(7, 150, 1);
const FULL: BlockPos = BlockPos::new(9, 150, 1);
const LAVA: BlockPos = BlockPos::new(11, 150, 1);
static MODULE: OnceLock<PreparedSolidFuel> = OnceLock::new();

pub fn register(jar: &Path) -> Result<DynamicBlockEntityRegistration> {
    let generator = prepare_solid_fuel(jar, Path::new(".aot-cache"))?;
    println!(
        "Tech Reborn ELF: {} (cache hit: {})",
        generator.module.display(),
        generator.cache_hit
    );
    MODULE
        .set(generator)
        .map_err(|_| "Tech Reborn module already installed")?;
    Block::register_dynamic(BlockRegistration {
        key: ID.into(),
        properties: vec![
            PropertyDefinition {
                name: "active".into(),
                kind: PropertyKind::Bool,
            },
            PropertyDefinition {
                name: "facing".into(),
                kind: PropertyKind::Enum(
                    ["north", "south", "west", "east"]
                        .map(String::from)
                        .to_vec(),
                ),
            },
        ],
        default_state: vec![("active".into(), "false".into())],
        hardness: 1.0,
        blast_resistance: 1.0,
        requires_correct_tool: false,
        sound_type: "metal".into(),
        luminance: 0,
        can_occlude: true,
        replaceable: false,
        map_color: 0,
        collision_shape: ShapeDefinition::FullCube,
        selection_shape: ShapeDefinition::FullCube,
        connect_rules: Vec::new(),
        drops: BlockDrops::SelfItem,
        tags: Vec::new(),
    })?;
    let item = Item::register_dynamic(ItemRegistration {
        key: ID.into(),
        components: Vec::new(),
        max_stack_size: Some(64),
    })?;
    Ok(DynamicBlockEntityRegistration {
        block: Block::link_dynamic_item(ID, item.id)?,
        id: ID,
        create: |nbt, pos| Arc::new(Generator::from_nbt(nbt, pos)),
    })
}

pub(super) struct Generator {
    pos: BlockPos,
    pub(super) nbt: Mutex<NbtCompound>,
    order: u64,
    reported_error: AtomicBool,
}

impl BlockEntity for Generator {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn resource_location(&self) -> &'static str {
        ID
    }
    fn get_position(&self) -> BlockPos {
        self.pos
    }
    fn from_nbt(nbt: &NbtCompound, pos: BlockPos) -> Self {
        let mut nbt = nbt.clone();
        nbt.put_string("id", ID.into());
        Self {
            pos,
            nbt: Mutex::new(nbt),
            order: super::energy::register_tick(),
            reported_error: AtomicBool::new(false),
        }
    }

    fn write_nbt(&self, nbt: &mut NbtCompound) {
        nbt.child_tags
            .extend(self.nbt.lock().unwrap().child_tags.clone());
    }

    fn chunk_data_nbt(&self) -> Option<NbtCompound> {
        Some(NbtCompound::new())
    }

    fn ordered_tick(&self) -> Option<u64> {
        Some(self.order)
    }

    fn tick(&self, world: &Arc<World>) {
        let (block, state) = world.get_block_and_state(&self.pos);
        if block.name != ID {
            return;
        }
        let result = {
            let mut nbt = self.nbt.lock().unwrap();
            super::energy::discharge(world, self.pos, &mut nbt, CAPACITY);
            MODULE
                .get()
                .unwrap()
                .tick_nbt(&mut nbt, CAPACITY, GENERATION, get_fuel)
        };
        match result {
            Ok(update) => {
                if let Some(active) = update.active {
                    let next = active_state(block, state.id, active);
                    if next != state.id {
                        world.set_block_state(&self.pos, next, BlockFlags::NOTIFY_LISTENERS);
                    }
                }
            }
            Err(error) => {
                if !self.reported_error.swap(true, Ordering::Relaxed) {
                    eprintln!("{ID} {:?}: {error}", self.pos);
                }
            }
        }
    }
}

fn get_fuel(stack: &NbtCompound) -> Result<GeneratorFuel> {
    let id = stack.get_string("id").ok_or("missing fuel ID")?;
    let item = Item::from_registry_key(id).ok_or("unknown fuel item")?;
    // shortcut: use Pumpkin's vanilla CookingFuel providers for plain stacks.
    if item.is_dynamic()
        || stack
            .get("components")
            .is_some_and(|tag| !tag.extract_compound().is_some_and(NbtCompound::is_empty))
    {
        return Err(format!("Combustible fuera del perfil: {id}").into());
    }
    let cooking_ticks = ItemStack::new(1, item)
        .get_data_component::<CookingFuelImpl>()
        .map_or(0, |fuel| i32::from(fuel.get_burn_ticks(false)));
    Ok(GeneratorFuel {
        cooking_ticks,
        returns_bucket: item == &Item::LAVA_BUCKET,
    })
}

fn active_state(block: &Block, current: BlockStateId, active: bool) -> BlockStateId {
    let info = block.dynamic_info().unwrap();
    let index = info.state_index(current).unwrap();
    let active = if active { "true" } else { "false" };
    block.states[usize::from(info.with_value(index, "active", active).unwrap())].id
}

pub fn seed(world: &Arc<World>, block: &Block) {
    for (pos, burn, duration, energy, fuel) in [
        (COAL, 0, 0, 0, Some("minecraft:coal")),
        (FULL, 2, 1600, 9995, None),
        (LAVA, 0, 0, 0, Some("minecraft:lava_bucket")),
    ] {
        place_seed(world, block, pos, burn, duration, energy, fuel);
    }
}

pub fn place_seed(
    world: &Arc<World>,
    block: &Block,
    pos: BlockPos,
    burn: i32,
    duration: i32,
    energy: i64,
    fuel: Option<&str>,
) {
    world.set_block_state(&pos, block.default_state.id, BlockFlags::NOTIFY_ALL);
    let entity = world.get_block_entity(&pos).expect("generator was created");
    let generator = entity.as_any().downcast_ref::<Generator>().unwrap();
    let mut nbt = generator.nbt.lock().unwrap();
    nbt.put_int("BurnTime", burn);
    nbt.put_int("TotalBurnTime", duration);
    let mut power = NbtCompound::new();
    power.put_long("energy", energy);
    nbt.put_compound("PowerAcceptor", power);
    let mut inventory = NbtCompound::new();
    let items = fuel.map(|id| {
        let mut item = NbtCompound::new();
        item.put_byte("Slot", 0);
        item.put_string("id", id.into());
        item.put_int("count", 1);
        item.into()
    });
    inventory.put_list("Items", items.into_iter().collect());
    nbt.put_compound("Items", inventory);
}

pub fn assert_tick(world: &World, block: &Block, tick: i32) {
    for (pos, burn, total, energy, fuel) in [
        (COAL, 401 - tick, 400, 10 * (tick - 1), None),
        (FULL, 2, 1600, 9995, None),
        (
            LAVA,
            5001 - tick,
            5000,
            10 * (tick - 1),
            Some("minecraft:bucket"),
        ),
    ] {
        let state = world.get_block_state(&pos);
        assert_eq!(state.id, active_state(block, block.default_state.id, true));
        let mut nbt = NbtCompound::new();
        world
            .get_block_entity(&pos)
            .unwrap()
            .write_internal(&mut nbt);
        assert_eq!(nbt.get_string("id"), Some(ID));
        assert_eq!(nbt.get_int("BurnTime"), Some(burn));
        assert_eq!(nbt.get_int("TotalBurnTime"), Some(total));
        assert_eq!(
            nbt.get_compound("PowerAcceptor")
                .unwrap()
                .get_long("energy"),
            Some(i64::from(energy))
        );
        let items = nbt
            .get_compound("Items")
            .unwrap()
            .get_list("Items")
            .unwrap();
        assert_eq!(items.len(), usize::from(fuel.is_some()));
        assert_eq!(
            items
                .first()
                .and_then(|item| item.extract_compound())
                .and_then(|item| item.get_string("id")),
            fuel
        );
    }
    println!("TECH_REBORN_WORLD_TICK_OK {tick}");
}

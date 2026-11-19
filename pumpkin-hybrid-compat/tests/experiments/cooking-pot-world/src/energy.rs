use pumpkin_core::{
    block::entities::{BlockEntity, DynamicBlockEntityRegistration},
    world::{BlockFlags, World},
};
use pumpkin_data::{
    Block, BlockDirection, BlockStateId,
    block_registry::{
        BlockDrops, BlockRegistration, PropertyDefinition, PropertyKind, ShapeDefinition,
    },
    item::Item,
    item_registry::ItemRegistration,
};
use pumpkin_hybrid_compat::{
    Result,
    aot::{PreparedEnergyTransfer, prepare_energy_transfer},
};
use pumpkin_nbt::{NbtCompound, tag::NbtTag};
use pumpkin_util::math::position::BlockPos;
use std::{
    path::Path,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};

pub(super) const STORAGE: &str = "techreborn:low_voltage_su";
const CAPACITY: i64 = 40_000;
const BATBOX_INPUT: i64 = 32;
pub(super) const GENERATOR_OUTPUT: i64 = 32;
pub(super) const FACING: [&str; 6] = ["down", "up", "north", "south", "west", "east"];
pub(super) static TRANSFER: OnceLock<PreparedEnergyTransfer> = OnceLock::new();

static NEXT_TICK_ORDER: AtomicU64 = AtomicU64::new(0);

pub(super) fn register_tick() -> u64 {
    NEXT_TICK_ORDER.fetch_add(1, Ordering::Relaxed)
}

pub fn register(jar: &Path) -> Result<DynamicBlockEntityRegistration> {
    let module = prepare_energy_transfer(jar, Path::new(".aot-cache"))?;
    println!(
        "Tech Reborn Energy ELF: {} (cache hit: {})",
        module.module.display(),
        module.cache_hit
    );
    TRANSFER
        .set(module)
        .map_err(|_| "Tech Reborn Energy module already installed")?;
    Block::register_dynamic(BlockRegistration {
        key: STORAGE.into(),
        properties: vec![PropertyDefinition {
            name: "facing".into(),
            // Fabric reconstructs block state IDs in the order of the Java property.
            kind: PropertyKind::Enum(
                ["north", "east", "south", "west", "up", "down"]
                    .map(String::from)
                    .to_vec(),
            ),
        }],
        default_state: vec![("facing".into(), "north".into())],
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
        key: STORAGE.into(),
        components: Vec::new(),
        max_stack_size: Some(64),
    })?;
    Ok(DynamicBlockEntityRegistration {
        block: Block::link_dynamic_item(STORAGE, item.id)?,
        id: STORAGE,
        create: |nbt, pos| Arc::new(Storage::from_nbt(nbt, pos)),
    })
}

struct Storage {
    pos: BlockPos,
    nbt: Mutex<NbtCompound>,
}

impl BlockEntity for Storage {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn resource_location(&self) -> &'static str {
        STORAGE
    }

    fn get_position(&self) -> BlockPos {
        self.pos
    }

    fn from_nbt(nbt: &NbtCompound, pos: BlockPos) -> Self {
        Self {
            pos,
            nbt: Mutex::new(nbt.clone()),
        }
    }

    fn write_nbt(&self, nbt: &mut NbtCompound) {
        nbt.child_tags
            .extend(self.nbt.lock().unwrap().child_tags.clone());
    }

    fn chunk_data_nbt(&self) -> Option<NbtCompound> {
        Some(NbtCompound::new())
    }
}

pub(super) fn discharge(
    world: &World,
    pos: BlockPos,
    source: &mut NbtCompound,
    source_capacity: i64,
) {
    let Some(mut available) =
        stored(source).filter(|amount| (1..=source_capacity).contains(amount))
    else {
        return;
    };
    for direction in BlockDirection::all() {
        let target_pos = pos.offset(direction.to_offset());
        let Some(state) = world.get_block_state_id_if_loaded(&target_pos) else {
            continue;
        };
        if !matches!(
            Block::from_state_id(state).name,
            STORAGE | super::cable::TIN
        ) {
            continue;
        }
        let Some(entity) = world.get_block_entity(&target_pos) else {
            continue;
        };
        let side = direction.opposite();
        let limit = available.min(GENERATOR_OUTPUT);
        let moved = if let Some(cable) = entity.as_any().downcast_ref::<super::cable::Cable>() {
            cable.accept(state, side, limit)
        } else if let Some(port) = machine_port(entity.as_ref(), state, side) {
            port.transfer(world, &target_pos, Flow::Insert, limit, true)
        } else {
            0
        };
        if moved != 0 {
            available -= moved;
            set_stored(source, available);
        }
        if available == 0 {
            break;
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Flow {
    Extract,
    Insert,
}

pub(super) struct MachinePort<'a> {
    nbt: &'a Mutex<NbtCompound>,
    capacity: i64,
    input: i64,
    output: i64,
}

impl MachinePort<'_> {
    pub(super) fn transfer(
        &self,
        world: &World,
        pos: &BlockPos,
        flow: Flow,
        limit: i64,
        commit: bool,
    ) -> i64 {
        let rate = match flow {
            Flow::Extract => self.output,
            Flow::Insert => self.input,
        };
        if rate == 0 {
            return 0;
        }
        let mut nbt = self.nbt.lock().unwrap();
        if !super::generator::power_active(&nbt, world, pos) {
            return 0;
        }
        let Some(current) = stored(&nbt).filter(|amount| (0..=self.capacity).contains(amount))
        else {
            return 0;
        };
        let room = match flow {
            Flow::Extract => current,
            Flow::Insert => self.capacity - current,
        };
        let moved = TRANSFER
            .get()
            .unwrap()
            .amount(limit, rate, room, rate, limit);
        if commit && moved != 0 {
            let updated = match flow {
                Flow::Extract => current - moved,
                Flow::Insert => current + moved,
            };
            set_stored(&mut nbt, updated);
        }
        moved
    }
}

pub(super) fn machine_port(
    entity: &dyn BlockEntity,
    state: BlockStateId,
    side: BlockDirection,
) -> Option<MachinePort<'_>> {
    let block = Block::from_state_id(state);
    if let Some(generator) = entity
        .as_any()
        .downcast_ref::<super::generator::Generator>()
        && block.name == super::generator::ID
    {
        return Some(MachinePort {
            nbt: &generator.nbt,
            capacity: super::generator::CAPACITY,
            input: 0,
            output: GENERATOR_OUTPUT,
        });
    }
    let storage = entity.as_any().downcast_ref::<Storage>()?;
    if block.name != STORAGE {
        return None;
    }
    let info = block.dynamic_info()?;
    let index = info.state_index(state)?;
    let output_side = info.value(index, "facing")? == FACING[usize::from(side.to_index())];
    Some(MachinePort {
        nbt: &storage.nbt,
        capacity: CAPACITY,
        input: if output_side { 0 } else { BATBOX_INPUT },
        output: if output_side { BATBOX_INPUT } else { 0 },
    })
}

pub(super) fn stored(nbt: &NbtCompound) -> Option<i64> {
    let Some(tag) = nbt.get("PowerAcceptor") else {
        return Some(0);
    };
    tag.extract_compound()?
        .get("energy")
        .map_or(Some(0), NbtTag::extract_long)
}

pub(super) fn set_stored(nbt: &mut NbtCompound, energy: i64) {
    let power = nbt
        .child_tags
        .entry("PowerAcceptor".into())
        .or_insert_with(|| NbtTag::Compound(NbtCompound::new()));
    let NbtTag::Compound(power) = power else {
        unreachable!("power was validated while locked");
    };
    power.put_long("energy", energy);
}

const CASES: [(i32, BlockDirection, i64, i64, Option<&str>); 4] = [
    (1, BlockDirection::East, 0, 0, Some("minecraft:coal")),
    (3, BlockDirection::East, 10, 39_997, None),
    (5, BlockDirection::West, 10, 0, None),
    (7, BlockDirection::East, 80, 0, None),
];

pub fn seed(world: &Arc<World>, generator: &Block) {
    for (x, facing, source, target, fuel) in CASES {
        let pos = BlockPos::new(x, 150, 6 + x);
        super::generator::place_seed(world, generator, pos, 0, 0, source, fuel);
        place_storage(
            world,
            pos.offset(BlockDirection::East.to_offset()),
            facing,
            target,
        );
    }
}

pub(super) fn place_storage(world: &Arc<World>, pos: BlockPos, facing: BlockDirection, level: i64) {
    let storage = Block::from_registry_key(STORAGE).unwrap();
    let info = storage.dynamic_info().unwrap();
    let facing = FACING[usize::from(facing.to_index())];
    let state = info.strict_index_from_props(&[("facing", facing)]).unwrap();
    world.set_block_state(
        &pos,
        storage.states[usize::from(state)].id,
        BlockFlags::NOTIFY_ALL,
    );
    let entity = world.get_block_entity(&pos).expect("storage was created");
    let storage = entity.as_any().downcast_ref::<Storage>().unwrap();
    set_stored(&mut storage.nbt.lock().unwrap(), level);
}

pub fn assert_tick(world: &World, tick: i32) {
    let expected: [(i64, i64); 4] = match tick {
        1 => [(0, 0), (7, 40_000), (10, 0), (48, 32)],
        2 => [(10, 0), (7, 40_000), (10, 0), (16, 64)],
        3 => [(10, 10), (7, 40_000), (10, 0), (0, 80)],
        _ => unreachable!(),
    };
    for ((x, facing, ..), (source, target)) in CASES.into_iter().zip(expected) {
        for (column, expected) in [(x, source), (x + 1, target)] {
            let pos = BlockPos::new(column, 150, 6 + x);
            let mut nbt = NbtCompound::new();
            world
                .get_block_entity(&pos)
                .unwrap()
                .write_internal(&mut nbt);
            assert_eq!(
                stored(&nbt),
                Some(expected),
                "energy at {pos:?}, tick {tick}"
            );
        }
        let pos = BlockPos::new(x + 1, 150, 6 + x);
        let (block, state) = world.get_block_and_state(&pos);
        let info = block.dynamic_info().unwrap();
        let index = info.state_index(state.id).unwrap();
        assert_eq!(
            info.value(index, "facing"),
            Some(FACING[usize::from(facing.to_index())])
        );
    }
    println!("TECH_REBORN_DIRECT_TRANSFER_OK {tick}");
}

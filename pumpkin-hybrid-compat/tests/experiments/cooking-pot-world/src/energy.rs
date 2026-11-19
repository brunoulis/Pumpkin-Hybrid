use pumpkin_core::{
    block::entities::{BlockEntity, DynamicBlockEntityRegistration},
    world::{BlockFlags, World},
};
use pumpkin_data::{
    Block, BlockDirection,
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
    sync::{Arc, Mutex, OnceLock},
};

const STORAGE: &str = "techreborn:low_voltage_su";
const CAPACITY: i64 = 40_000;
const BATBOX_INPUT: i64 = 32;
const GENERATOR_OUTPUT: i64 = 32;
const FACING: [&str; 6] = ["down", "up", "north", "south", "west", "east"];
static TRANSFER: OnceLock<PreparedEnergyTransfer> = OnceLock::new();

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
        if !world.level.is_chunk_loaded(&target_pos.chunk_position()) {
            continue;
        }
        let (block, state) = world.get_block_and_state(&target_pos);
        if block.name != STORAGE {
            continue;
        }
        let info = block.dynamic_info().unwrap();
        let index = info.state_index(state.id).unwrap();
        let input_side = FACING[usize::from(direction.opposite().to_index())];
        if info.value(index, "facing") == Some(input_side) {
            continue;
        }
        let Some(entity) = world.get_block_entity(&target_pos) else {
            continue;
        };
        let Some(storage) = entity.as_any().downcast_ref::<Storage>() else {
            continue;
        };
        // The caller holds the generator lock. This profile only moves energy
        // to passive storage, which never locks a generator.
        let mut target = storage.nbt.lock().unwrap();
        let Some(present) = stored(&target).filter(|amount| (0..=CAPACITY).contains(amount)) else {
            continue;
        };
        let moved = TRANSFER.get().unwrap().amount(
            available,
            GENERATOR_OUTPUT,
            CAPACITY - present,
            BATBOX_INPUT,
            i64::MAX,
        );
        if moved != 0 {
            available -= moved;
            set_stored(source, available);
            set_stored(&mut target, present + moved);
        }
        if available == 0 {
            break;
        }
    }
}

fn stored(nbt: &NbtCompound) -> Option<i64> {
    let Some(tag) = nbt.get("PowerAcceptor") else {
        return Some(0);
    };
    tag.extract_compound()?
        .get("energy")
        .map_or(Some(0), NbtTag::extract_long)
}

fn set_stored(nbt: &mut NbtCompound, energy: i64) {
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
    let storage = Block::from_registry_key(STORAGE).unwrap();
    let info = storage.dynamic_info().unwrap();
    for (x, facing, source, target, fuel) in CASES {
        let pos = BlockPos::new(x, 150, 6 + x);
        super::generator::place_seed(world, generator, pos, 0, 0, source, fuel);
        let pos = pos.offset(BlockDirection::East.to_offset());
        let facing = FACING[usize::from(facing.to_index())];
        let state = info.strict_index_from_props(&[("facing", facing)]).unwrap();
        world.set_block_state(
            &pos,
            storage.states[usize::from(state)].id,
            BlockFlags::NOTIFY_ALL,
        );
        let entity = world.get_block_entity(&pos).expect("storage was created");
        let storage = entity.as_any().downcast_ref::<Storage>().unwrap();
        set_stored(&mut storage.nbt.lock().unwrap(), target);
    }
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

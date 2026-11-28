//! Formations 1.0.4's structure processors, native for the pinned library. Its
//! `StructureTemplateMixin` runs them in `processBlockInfos`, over every block of the template
//! before vanilla's processors: each sees the block's unrotated state, its world position and
//! the template's original blocks, and a processor that throws leaves the block as it was.
//! The engine's template pre-pass gives the same view.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, OnceLock},
};

use pumpkin_core::world::loot::enchant_item;
use pumpkin_data::{
    Block, BlockDirection, BlockState, Property,
    data_component_impl::PotionContentsImpl,
    item::Item,
    item_stack::ItemStack,
    potion::Potion,
    tag::{RegistryKey, get_tag_values},
};
use pumpkin_hybrid_compat::{Result, worldgen::formations::BiomeTables};
use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use pumpkin_util::loot_table::LootEnchantmentOptions;
use pumpkin_util::{
    math::{position::BlockPos, vector3::Vector3},
    random::{RandomGenerator, RandomImpl, hash_block_pos, legacy_rand::LegacyRand},
};
use pumpkin_world::generation::structure::template::{
    PrePass, install_pre_pass, processor::CustomProcessor,
};

/// A Formations processor with its codec's values.
pub(super) enum Processor {
    BiomeReplacements,
    BlockAge {
        mossiness: f32,
        degradation: f32,
        disintegration: f32,
    },
    BedColor,
    PlantGrowth {
        min: f32,
        max: f32,
    },
    Bookshelves {
        chance: f32,
        min_levels: i32,
        max_levels: i32,
        allow_curses: bool,
    },
    BrewingStands {
        chance: f32,
    },
    RespawnAnchors {
        min: i32,
        max: i32,
    },
}

impl Processor {
    pub(super) fn custom(self) -> Result<CustomProcessor> {
        if TABLES.get().is_none() {
            return Err("procesador de Formations sin la biblioteca Formations fijada".into());
        }
        Ok(CustomProcessor(Arc::new(self)))
    }
}

/// `BiomeReplacementProcessor`'s tables by engine ids.
struct Tables {
    replacements: HashMap<u8, HashMap<u16, &'static Block>>,
    soil: HashMap<u8, HashMap<u16, &'static Block>>,
    replaceable: HashSet<u16>,
}

static TABLES: OnceLock<Tables> = OnceLock::new();

/// Installs the pre-pass when `mods/` has the pinned Formations JAR, with its tables.
pub(super) fn install_from_mods() -> Result<()> {
    let folder = std::env::current_dir()?.join("mods");
    let Ok(entries) = std::fs::read_dir(&folder) else {
        return Ok(());
    };
    for entry in entries {
        let path = entry?.path();
        if path.extension().is_none_or(|extension| extension != "jar") {
            continue;
        }
        let hash = pumpkin_hybrid_compat::checksum::digest(std::fs::File::open(&path)?)?;
        if pumpkin_hybrid_compat::worldgen::host_runtime(&hash) == Some("formations") {
            let tables = pumpkin_hybrid_compat::worldgen::formations::read_biome_tables(&path)
                .map_err(|error| format!("{}: {error}", path.display()))?;
            return install(tables);
        }
    }
    Ok(())
}

/// Installs the pre-pass with the tables read from the pinned JAR.
fn install(tables: BiomeTables) -> Result<()> {
    let block = |name: &str| {
        Block::from_name(name).ok_or_else(|| format!("Formations: bloque {name} desconocido"))
    };
    let biome = |name: &str| {
        pumpkin_data::biome_registry::by_name(name)
            .map(|biome| biome.id)
            .ok_or_else(|| format!("Formations: bioma {name} desconocido"))
    };
    let resolve =
        |map: std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>| {
            map.into_iter()
                .map(|(name, pairs)| {
                    let pairs = pairs
                        .into_iter()
                        .map(|(from, to)| Ok((block(&from)?.id.as_u16(), block(&to)?)))
                        .collect::<Result<_>>()?;
                    Ok((biome(&name)?, pairs))
                })
                .collect::<Result<_>>()
        };
    let tables = Tables {
        replacements: resolve(tables.replacements)?,
        soil: resolve(tables.soil)?,
        replaceable: tables
            .replaceable
            .iter()
            .map(|name| Ok(block(name)?.id.as_u16()))
            .collect::<Result<_>>()?,
    };
    TABLES
        .set(tables)
        .map_err(|_| "tablas de Formations ya instaladas")?;
    install_pre_pass(Box::new(pre_pass))?;
    Ok(())
}

#[derive(Clone)]
struct Instance {
    state: Option<&'static BlockState>,
    nbt: Option<NbtCompound>,
}

fn pre_pass(pass: &mut PrePass<'_>) {
    let Some(tables) = TABLES.get() else {
        return;
    };
    let processors: Vec<&Processor> = pass
        .processors
        .iter()
        .filter_map(|custom| custom.0.downcast_ref::<Processor>())
        .collect();
    if processors.is_empty() {
        return;
    }
    // The template's own blocks, as `blockView`: it never sees what the processors change.
    let view: HashMap<Vector3<i32>, Option<&'static BlockState>> = pass
        .blocks
        .iter()
        .map(|block| (block.pos, block.state))
        .collect();
    let context = Context {
        tables,
        view: &view,
        world: pass.world,
        biome: pass.reference.and_then(|reference| reference.biome),
        rotation: pass.rotation,
    };
    for block in &mut pass.blocks {
        let mut instance = Instance {
            state: block.state,
            nbt: block.nbt.take(),
        };
        for processor in &processors {
            // `None` is an exception Formations catches: the block stays as it was.
            if let Some(next) = processor.process(&instance, block.pos, &context) {
                instance = next;
            }
        }
        block.state = instance.state;
        block.nbt = instance.nbt;
    }
}

struct Context<'a> {
    tables: &'a Tables,
    view: &'a HashMap<Vector3<i32>, Option<&'static BlockState>>,
    world: &'a dyn Fn(&Vector3<i32>) -> pumpkin_data::BlockStateId,
    biome: Option<u8>,
    rotation: pumpkin_data::Rotation,
}

/// `StructurePlaceSettings.getRandom(pos)` with no random set: a new legacy random per call.
fn random(pos: Vector3<i32>) -> LegacyRand {
    LegacyRand::from_seed(hash_block_pos(pos.x, pos.y, pos.z) as u64)
}

pub(super) fn block_of(state: &BlockState) -> &'static Block {
    Block::from_state_id(state.id)
}

pub(super) fn pairs(state: &BlockState) -> Vec<(&'static str, &'static str)> {
    block_of(state)
        .properties(state.id)
        .map(|properties| {
            properties
                .to_props()
                .into_iter()
                .map(|property| (property.key_str(), property.value_str()))
                .collect()
        })
        .unwrap_or_default()
}

fn has(state: &BlockState, key: &str) -> bool {
    pairs(state).iter().any(|(name, _)| *name == key)
}

fn value(state: &BlockState, key: &str) -> Option<&'static str> {
    pairs(state)
        .into_iter()
        .find(|(name, _)| *name == key)
        .map(|(_, value)| value)
}

/// `block`'s state with these properties; the others keep the block's defaults.
pub(super) fn build(block: &'static Block, set: &[(&str, &str)]) -> &'static BlockState {
    let mut properties: Vec<Property> = pairs(block.default_state)
        .into_iter()
        .filter_map(|(key, value)| Property::from_str_pair(key, value))
        .collect();
    // A block without properties has its one state; `from_properties` refuses it.
    if properties.is_empty() {
        return block.default_state;
    }
    for (key, value) in set {
        if let Some(property) = Property::from_str_pair(key, value)
            && let Some(slot) = properties.iter_mut().find(|known| known.key_str() == *key)
        {
            *slot = property;
        }
    }
    BlockState::from_id(block.from_properties(&properties).to_state_id(block))
}

/// `state.setValue(key, value)`.
pub(super) fn with(state: &'static BlockState, key: &str, value: &str) -> &'static BlockState {
    let mut set = pairs(state);
    if let Some(slot) = set.iter_mut().find(|(name, _)| *name == key) {
        slot.1 = Property::from_str_pair(key, value).map_or(slot.1, Property::value_str);
    }
    build(block_of(state), &set)
}

/// `target.withPropertiesOf(source)`.
pub(super) fn with_properties_of(target: &'static Block, source: &BlockState) -> &'static BlockState {
    build(target, &pairs(source))
}

/// `new BlockInstance(state, state.is(original) ? nbt : null)`.
fn changed(original: &Instance, state: &'static BlockState) -> Instance {
    let same = original
        .state
        .is_some_and(|old| block_of(old).id == block_of(state).id);
    Instance {
        state: Some(state),
        nbt: if same { original.nbt.clone() } else { None },
    }
}

fn is(state: &BlockState, name: &str) -> bool {
    block_of(state).name == name
}

/// `Math.round(float)`.
fn round(value: f32) -> i32 {
    (f64::from(value) + 0.5).floor() as i32
}

impl Processor {
    fn process(
        &self,
        block: &Instance,
        pos: Vector3<i32>,
        context: &Context<'_>,
    ) -> Option<Instance> {
        match *self {
            Self::BiomeReplacements => Some(biome_replacement(block, pos, context)),
            Self::BlockAge {
                mossiness,
                degradation,
                disintegration,
            } => block_age(block, pos, (mossiness, degradation, disintegration)),
            Self::BedColor => Some(bed_color(block, pos, context)),
            Self::PlantGrowth { min, max } => Some(plant_growth(block, pos, min, max)),
            Self::RespawnAnchors { min, max } => {
                let state = block.state.filter(|state| is(state, "respawn_anchor"));
                let Some(state) = state else {
                    return Some(block.clone());
                };
                // `nextInt(0)` throws when the charges are equal.
                if max - min <= 0 {
                    return None;
                }
                let charges = min + random(pos).next_bounded_i32(max - min);
                Some(Instance {
                    state: Some(with(state, "charges", &charges.to_string())),
                    nbt: block.nbt.clone(),
                })
            }
            Self::Bookshelves {
                chance,
                min_levels,
                max_levels,
                allow_curses,
            } => bookshelf(block, pos, (chance, min_levels, max_levels, allow_curses)),
            Self::BrewingStands { chance } => brewing_stand(block, pos, chance),
        }
    }
}

fn biome_replacement(block: &Instance, pos: Vector3<i32>, context: &Context<'_>) -> Instance {
    let Some(original) = block.state else {
        return block.clone();
    };
    let id = block_of(original).id.as_u16();
    if original.is_air() || !context.tables.replaceable.contains(&id) {
        return block.clone();
    }
    let Some(biome) = context.biome else {
        return block.clone();
    };
    let above = Vector3::new(pos.x, pos.y + 1, pos.z);
    let above_state = context
        .view
        .get(&above)
        .copied()
        .flatten()
        .unwrap_or_else(|| BlockState::from_id((context.world)(&above)));
    let soil =
        context.tables.soil.get(&biome).filter(|soil| {
            soil.contains_key(&id) && !above_state.is_side_solid(BlockDirection::Down)
        });
    let Some(target) = soil
        .or_else(|| context.tables.replacements.get(&biome))
        .and_then(|replacements| replacements.get(&id))
    else {
        return block.clone();
    };
    changed(block, with_properties_of(target, original))
}

const DISINTEGRATABLE: [&str; 29] = [
    "stone_bricks",
    "stone_brick_stairs",
    "stone_brick_slab",
    "stone_brick_wall",
    "cracked_stone_bricks",
    "chiseled_stone_bricks",
    "cobblestone",
    "cobblestone_stairs",
    "cobblestone_slab",
    "cobblestone_wall",
    "mossy_stone_bricks",
    "mossy_stone_brick_stairs",
    "mossy_stone_brick_slab",
    "mossy_cobblestone",
    "mossy_cobblestone_stairs",
    "mossy_cobblestone_slab",
    "mossy_cobblestone_wall",
    "sandstone",
    "sandstone_stairs",
    "sandstone_slab",
    "sandstone_wall",
    "cut_sandstone",
    "chiseled_sandstone",
    "red_sandstone",
    "red_sandstone_stairs",
    "red_sandstone_slab",
    "red_sandstone_wall",
    "cut_red_sandstone",
    "chiseled_red_sandstone",
];
/// As Formations' `BLOCK_TO_STAIR`, whose red sandstone gives sandstone stairs.
const TO_STAIR: [(&str, &str); 5] = [
    ("stone_bricks", "stone_brick_stairs"),
    ("cobblestone", "cobblestone_stairs"),
    ("sandstone", "sandstone_stairs"),
    ("red_sandstone", "sandstone_stairs"),
    ("deepslate_bricks", "deepslate_brick_stairs"),
];
const TO_SLAB: [(&str, &str); 5] = [
    ("stone_brick_stairs", "stone_brick_slab"),
    ("cobblestone_stairs", "cobblestone_slab"),
    ("sandstone_stairs", "sandstone_slab"),
    ("red_sandstone_stairs", "red_sandstone_slab"),
    ("deepslate_brick_stairs", "deepslate_brick_slab"),
];
const TO_MOSSY: [(&str, &[&str]); 10] = [
    (
        "stone_bricks",
        &["mossy_stone_bricks", "cracked_stone_bricks"],
    ),
    ("stone_brick_stairs", &["mossy_stone_brick_stairs"]),
    ("stone_brick_slab", &["mossy_stone_brick_slab"]),
    ("stone_brick_wall", &["mossy_stone_brick_wall"]),
    ("cobblestone", &["mossy_cobblestone"]),
    ("cobblestone_stairs", &["mossy_cobblestone_stairs"]),
    ("cobblestone_slab", &["mossy_cobblestone_slab"]),
    ("cobblestone_wall", &["mossy_cobblestone_wall"]),
    ("deepslate_bricks", &["cracked_deepslate_bricks"]),
    (
        "polished_blackstone_bricks",
        &["cracked_polished_blackstone_bricks"],
    ),
];
/// `Direction.Plane.HORIZONTAL`'s faces.
const HORIZONTAL: [&str; 4] = ["north", "east", "south", "west"];

fn named(name: &str) -> &'static Block {
    Block::from_name(name).unwrap_or(&Block::AIR)
}

fn lookup<'a, T>(table: &'a [(&str, T)], state: &BlockState) -> Option<&'a T> {
    let name = block_of(state).name;
    table
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value)
}

/// `FormationsBlockAgeProcessor.processBlock`; a block already removed throws.
fn block_age(
    block: &Instance,
    pos: Vector3<i32>,
    (mossiness, degradation, disintegration): (f32, f32, f32),
) -> Option<Instance> {
    let original = block.state?;
    let mut random = random(pos);
    let mut state = original;
    if DISINTEGRATABLE.contains(&block_of(state).name) && random.next_f32() < disintegration {
        return Some(Instance {
            state: None,
            nbt: None,
        });
    }
    if let Some(stair) = lookup(&TO_STAIR, state)
        && random.next_f32() < degradation
    {
        state = with_properties_of(named(stair), state);
        if has(state, "facing") {
            let facing = HORIZONTAL[random.next_bounded_i32(4) as usize];
            state = with(state, "facing", facing);
        }
        if has(state, "half") {
            state = with(
                state,
                "half",
                if random.next_bool() { "top" } else { "bottom" },
            );
        }
    }
    if let Some(slab) = lookup(&TO_SLAB, state)
        && random.next_f32() < degradation
    {
        let top = match value(state, "half") {
            Some(half) => half == "top",
            None => random.next_bool(),
        };
        state = with_properties_of(named(slab), state);
        if has(state, "type") {
            state = with(state, "type", if top { "top" } else { "bottom" });
        }
    }
    if let Some(options) = lookup(&TO_MOSSY, state)
        && random.next_f32() < mossiness
    {
        let choice = options[random.next_bounded_i32(options.len() as i32) as usize];
        state = with_properties_of(named(choice), state);
    }
    Some(if state.id == original.id {
        block.clone()
    } else {
        changed(block, state)
    })
}

/// `BedColorProcessor`: a colour drawn from the head's position. Formations' list of colours
/// follows an immutable map's key order, which the JDK salts per run, so the colour a position
/// gets in Fabric changes between runs; this takes the colours in `DyeColor` order.
fn bed_color(block: &Instance, pos: Vector3<i32>, context: &Context<'_>) -> Instance {
    const COLORS: [&str; 16] = [
        "white",
        "orange",
        "magenta",
        "light_blue",
        "yellow",
        "lime",
        "pink",
        "gray",
        "light_gray",
        "cyan",
        "purple",
        "blue",
        "brown",
        "green",
        "red",
        "black",
    ];
    let Some(state) = block
        .state
        .filter(|state| block_of(state).name.ends_with("_bed"))
    else {
        return block.clone();
    };
    let head = if value(state, "part") == Some("head") {
        pos
    } else {
        let facing = value(state, "facing").unwrap_or("north");
        let index = HORIZONTAL
            .iter()
            .position(|face| *face == facing)
            .unwrap_or(0);
        let turns = match context.rotation {
            pumpkin_data::Rotation::None => 0,
            pumpkin_data::Rotation::Clockwise90 => 1,
            pumpkin_data::Rotation::Rotate180 => 2,
            pumpkin_data::Rotation::CounterClockwise90 => 3,
        };
        let (dx, dz) = [(0, -1), (1, 0), (0, 1), (-1, 0)][(index + turns) % 4];
        Vector3::new(pos.x + dx, pos.y, pos.z + dz)
    };
    let seed = BlockPos::new(head.x, head.y, head.z).as_long();
    let color = COLORS[LegacyRand::from_seed(seed as u64).next_bounded_i32(16) as usize];
    Instance {
        state: Some(with_properties_of(named(&format!("{color}_bed")), state)),
        nbt: block.nbt.clone(),
    }
}

fn plant_growth(block: &Instance, pos: Vector3<i32>, min: f32, max: f32) -> Instance {
    let Some(state) = block.state else {
        return block.clone();
    };
    // `CropBlock` and its subclasses, `StemBlock` and `NetherWartBlock`, with their top age.
    let (max_age, crop) = match block_of(state).name {
        "wheat" | "carrots" | "potatoes" => (7, true),
        "beetroots" => (3, true),
        "torchflower_crop" => (2, true),
        "pumpkin_stem" | "melon_stem" => (7, false),
        "nether_wart" => (3, false),
        _ => return block.clone(),
    };
    let age = round((min + random(pos).next_f32() * (max - min)) * max_age as f32).to_string();
    let grown = if crop {
        // `getStateForAge`: the default state with the age.
        with(block_of(state).default_state, "age", &age)
    } else {
        with(state, "age", &age)
    };
    Instance {
        state: Some(grown),
        nbt: block.nbt.clone(),
    }
}

/// The occupied slots of an `Items` list, by `Slot`.
fn slots(nbt: Option<&NbtCompound>, size: usize) -> Vec<Option<NbtCompound>> {
    let mut slots = vec![None; size];
    if let Some(NbtTag::List(items)) = nbt.and_then(|nbt| nbt.get("Items")) {
        for item in items {
            if let NbtTag::Compound(item) = item
                && let Some(slot) = item.get_byte("Slot")
                && let Some(entry) = slots.get_mut(slot as usize)
            {
                *entry = Some(item.clone());
            }
        }
    }
    slots
}

/// `ContainerHelper.saveAllItems` merged into the block's NBT.
fn with_items(nbt: Option<&NbtCompound>, slots: Vec<Option<NbtCompound>>) -> NbtCompound {
    let mut nbt = nbt.cloned().unwrap_or_default();
    let items = slots
        .into_iter()
        .enumerate()
        .filter_map(|(slot, item)| {
            let mut item = item?;
            item.put_byte("Slot", slot as i8);
            Some(NbtTag::Compound(item))
        })
        .collect();
    nbt.put("Items", NbtTag::List(items));
    nbt
}

fn bookshelf(
    block: &Instance,
    pos: Vector3<i32>,
    (chance, min_levels, max_levels, allow_curses): (f32, i32, i32, bool),
) -> Option<Instance> {
    let Some(mut state) = block.state.filter(|state| is(state, "chiseled_bookshelf")) else {
        return Some(block.clone());
    };
    let mut books = slots(block.nbt.as_ref(), 6);
    let options: Vec<std::borrow::Cow<'static, str>> =
        get_tag_values(RegistryKey::Enchantment, "minecraft:on_random_loot")
            .unwrap_or_default()
            .iter()
            .filter(|name| {
                allow_curses
                    || !get_tag_values(RegistryKey::Enchantment, "minecraft:curse")
                        .unwrap_or_default()
                        .contains(name)
            })
            .map(|name| std::borrow::Cow::Borrowed(*name))
            .collect();
    let options = LootEnchantmentOptions::Enchantments(options.into());
    let mut random = RandomGenerator::Legacy(random(pos));
    for (slot, book) in books.iter_mut().enumerate() {
        if book.is_none() && random.next_f32() < chance {
            // `nextInt` throws for a range below one level.
            if max_levels - min_levels + 1 <= 0 {
                return None;
            }
            let levels = random.next_bounded_i32(max_levels - min_levels + 1) + min_levels;
            *book = enchant_item(&mut random, &Item::BOOK, levels, Some(&options)).to_nbt();
            state = with(state, &format!("slot_{slot}_occupied"), "true");
        }
    }
    Some(Instance {
        state: Some(state),
        nbt: Some(with_items(block.nbt.as_ref(), books)),
    })
}

fn brewing_stand(block: &Instance, pos: Vector3<i32>, chance: f32) -> Option<Instance> {
    let Some(mut state) = block.state.filter(|state| is(state, "brewing_stand")) else {
        return Some(block.clone());
    };
    let potions: Vec<&'static Potion> = (0..=u8::MAX).filter_map(Potion::from_id).collect();
    let mut bottles = slots(block.nbt.as_ref(), 5);
    let mut random = random(pos);
    for (slot, bottle) in bottles.iter_mut().take(3).enumerate() {
        if bottle.is_none() && random.next_f32() < chance {
            // `BuiltInRegistries.POTION.getRandom`: a potion by registry id.
            let potion = potions[random.next_bounded_i32(potions.len() as i32) as usize];
            let item = if random.next_f32() < 0.4 {
                &Item::POTION
            } else if random.next_f32() < 0.66 {
                &Item::SPLASH_POTION
            } else {
                &Item::LINGERING_POTION
            };
            let mut stack = ItemStack::new(1, item);
            stack.set_data_component(PotionContentsImpl {
                potion_id: Some(i32::from(potion.id)),
                custom_color: None,
                custom_effects: Vec::new(),
                custom_name: None,
            });
            *bottle = stack.to_nbt();
            state = with(state, &format!("has_bottle_{slot}"), "true");
        }
    }
    Some(Instance {
        state: Some(state),
        nbt: Some(with_items(block.nbt.as_ref(), bottles)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_rounds_halves_up() {
        assert_eq!(round(2.5), 3);
        assert_eq!(round(-2.5), -2);
        assert_eq!(round(6.999), 7);
    }

    #[test]
    fn block_age_keeps_a_block_that_has_no_age() {
        let dirt = Instance {
            state: Some(Block::DIRT.default_state),
            nbt: None,
        };
        let aged = block_age(&dirt, Vector3::new(1, 2, 3), (1.0, 1.0, 1.0)).unwrap();
        assert_eq!(aged.state.unwrap().id, Block::DIRT.default_state.id);
        // Planks have no properties, and copying a stair's onto them keeps their one state.
        let planks = with_properties_of(&Block::OAK_PLANKS, Block::OAK_STAIRS.default_state);
        assert_eq!(planks.id, Block::OAK_PLANKS.default_state.id);
        // A removed block throws, and Formations keeps it removed.
        let removed = Instance {
            state: None,
            nbt: None,
        };
        assert!(block_age(&removed, Vector3::new(1, 2, 3), (1.0, 1.0, 1.0)).is_none());
    }
}

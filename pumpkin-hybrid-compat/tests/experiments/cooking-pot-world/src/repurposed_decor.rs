//! Repurposed Structures 7.8.4's remaining features: its mobs, configurable corals, underwater
//! block piles, ocean temperature selector, connected blocks and structure breakage. Ported
//! from its 7.8.4 sources (LGPL-3.0).

use pumpkin_data::{Block, BlockDirection, BlockState, tag::RegistryKey};
use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use pumpkin_util::{
    math::{position::BlockPos, vector3::Vector3},
    random::{
        RandomGenerator, RandomImpl, legacy_rand::LegacyRand, worldgen_random::WorldgenRandom,
        xoroshiro128::Xoroshiro,
    },
};
use pumpkin_world::generation::{
    block_state_provider::BlockStateProvider,
    feature::{configured_features::FeatureWorld, placed_features::PlacedFeatureWrapper},
};

use super::formations_processors::{block_of, pairs, with};
use super::repurposed_features::{connect_block, has_fluid, is_water, state, tagged};

/// A mob of `Skeletons` or `SkeletonHorseman`.
pub(super) struct Skeleton {
    pub held: Option<String>,
    pub armor: [Option<String>; 4],
    pub speed: f32,
    pub health: i32,
}

/// The block sets of a configurable coral, in their holder sets' order.
pub(super) struct Corals {
    pub main: Vec<&'static Block>,
    pub wall: Vec<&'static Block>,
    pub floor: Vec<&'static Block>,
}

#[derive(Clone, Copy)]
pub(super) enum CoralShape {
    Tree,
    Mushroom,
    Claw,
}

pub(super) enum Extra {
    Skeleton(Skeleton),
    SkeletonHorseman(Skeleton),
    WitherSkeletonWithBow,
    ShulkerMob,
    DrownedWithArmor,
    PostProcessConnectingBlocks,
    Breakage(f32),
    Coral(CoralShape, Corals),
    UnderwaterBlockPile(BlockStateProvider),
    OceanTemperature { warm: Vec<PlacedFeatureWrapper>, cold: Vec<PlacedFeatureWrapper> },
}

/// A block holder set: a `#tag` in its order, or a list.
pub(super) fn block_list(names: &[String]) -> Vec<&'static Block> {
    let mut blocks = Vec::new();
    for name in names {
        if let Some(tag) = name.strip_prefix('#') {
            for id in pumpkin_data::tag::get_tag_ids(RegistryKey::Block, tag).unwrap_or(&[]) {
                if let Some(id) = pumpkin_data::BlockId::new(*id) {
                    blocks.push(Block::from_id(id));
                }
            }
        } else if let Some(block) = Block::from_name(name) {
            blocks.push(block);
        }
    }
    blocks
}

const ARMOR_SLOTS: [&str; 4] = ["head", "chest", "legs", "feet"];

fn item(id: &str) -> NbtCompound {
    let mut nbt = NbtCompound::new();
    nbt.put_string("id", id.to_owned());
    nbt.put_int("count", 1);
    nbt
}

fn mob(id: &str, x: f64, y: f64, z: f64) -> NbtCompound {
    let mut nbt = NbtCompound::new();
    nbt.put_string("id", id.to_owned());
    nbt.put("Pos", NbtTag::List(vec![x.into(), y.into(), z.into()]));
    nbt.put_bool("PersistenceRequired", true);
    nbt
}

/// `GeneralUtils.enchantRandomly`'s draw.
// shortcut: the item is never enchanted, so a hit draws no enchantment; only entities differ.
fn enchant_roll(random: &mut RandomGenerator, chance: f32) {
    let _ = random.next_f32() < chance;
}

impl Skeleton {
    /// The skeleton's equipment and attributes, drawing as `Skeletons.place` does.
    fn entity(&self, random: &mut RandomGenerator, held_chance: f32, pos: (f64, f64, f64)) -> NbtCompound {
        let mut nbt = mob("minecraft:skeleton", pos.0, pos.1, pos.2);
        let mut equipment = NbtCompound::new();
        if let Some(held) = &self.held {
            enchant_roll(random, held_chance);
            nbt.put_bool("LeftHanded", random.next_f32() < 0.05);
            equipment.put("mainhand", NbtTag::Compound(item(held)));
        }
        for (slot, armor) in ARMOR_SLOTS.into_iter().zip(&self.armor) {
            if let Some(armor) = armor {
                enchant_roll(random, 0.075);
                equipment.put(slot, NbtTag::Compound(item(armor)));
            }
        }
        if !equipment.child_tags.is_empty() {
            nbt.put("equipment", NbtTag::Compound(equipment));
        }
        nbt.put_float("Health", self.health as f32);
        let attribute = |id: &str, base: f64| {
            let mut entry = NbtCompound::new();
            entry.put_string("id", id.to_owned());
            entry.put_double("base", base);
            NbtTag::Compound(entry)
        };
        nbt.put(
            "attributes",
            NbtTag::List(vec![
                attribute("minecraft:max_health", f64::from(self.health)),
                attribute("minecraft:movement_speed", f64::from(self.speed)),
            ]),
        );
        nbt
    }
}

const ALL: [BlockDirection; 6] = [
    BlockDirection::Down,
    BlockDirection::Up,
    BlockDirection::North,
    BlockDirection::South,
    BlockDirection::West,
    BlockDirection::East,
];
const HORIZONTAL: [BlockDirection; 4] = [BlockDirection::North, BlockDirection::East, BlockDirection::South, BlockDirection::West];

fn step(pos: Vector3<i32>, direction: BlockDirection, distance: i32) -> Vector3<i32> {
    let v = direction.to_offset();
    Vector3::new(pos.x + v.x * distance, pos.y + v.y * distance, pos.z + v.z * distance)
}

fn name(direction: BlockDirection) -> &'static str {
    match direction {
        BlockDirection::Down => "down",
        BlockDirection::Up => "up",
        BlockDirection::North => "north",
        BlockDirection::South => "south",
        BlockDirection::West => "west",
        BlockDirection::East => "east",
    }
}

fn clockwise(direction: BlockDirection) -> BlockDirection {
    match direction {
        BlockDirection::North => BlockDirection::East,
        BlockDirection::East => BlockDirection::South,
        BlockDirection::South => BlockDirection::West,
        BlockDirection::West => BlockDirection::North,
        other => other,
    }
}

fn opposite(direction: BlockDirection) -> BlockDirection {
    match direction {
        BlockDirection::North => BlockDirection::South,
        BlockDirection::South => BlockDirection::North,
        BlockDirection::East => BlockDirection::West,
        BlockDirection::West => BlockDirection::East,
        BlockDirection::Up => BlockDirection::Down,
        BlockDirection::Down => BlockDirection::Up,
    }
}

fn shuffle<T>(list: &mut [T], random: &mut RandomGenerator) {
    for i in (1..list.len()).rev() {
        let j = random.next_bounded_i32(i as i32 + 1) as usize;
        list.swap(i, j);
    }
}

fn water_fluid(state: &BlockState) -> bool {
    is_water(state)
}

impl Extra {
    pub(super) fn place(&self, world: &mut dyn FeatureWorld, random: &mut RandomGenerator, origin: BlockPos) -> bool {
        let at = origin.0;
        let (x, y, z) = (f64::from(at.x) + 0.5, f64::from(at.y), f64::from(at.z) + 0.5);
        match self {
            Self::Skeleton(skeleton) => {
                let nbt = skeleton.entity(random, 0.333, (x, y, z));
                world.add_entity(nbt);
                true
            }
            Self::SkeletonHorseman(skeleton) => {
                let mut horse = mob("minecraft:skeleton_horse", x, y, z);
                let rider = skeleton.entity(random, 0.1, (x, y + 1.0, z));
                horse.put("Passengers", NbtTag::List(vec![NbtTag::Compound(rider)]));
                world.add_entity(horse);
                true
            }
            Self::WitherSkeletonWithBow => {
                let mut nbt = mob("minecraft:wither_skeleton", x, y - 1.0, z);
                let bonus = random.next_gaussian() * 0.3 + 0.5;
                let mut modifier = NbtCompound::new();
                modifier.put_string("id", "repurposed_structures:random_spawn_bonus".to_owned());
                modifier.put_double("amount", bonus);
                modifier.put_string("operation", "add_multiplied_base".to_owned());
                let mut range = NbtCompound::new();
                range.put_string("id", "minecraft:follow_range".to_owned());
                range.put_double("base", 32.0);
                range.put("modifiers", NbtTag::List(vec![NbtTag::Compound(modifier)]));
                nbt.put("attributes", NbtTag::List(vec![NbtTag::Compound(range)]));
                let mut bow = item("minecraft:bow");
                let mut levels = NbtCompound::new();
                for (enchantment, level) in [("flame", 1), ("punch", 2), ("power", 2), ("vanishing_curse", 1), ("binding_curse", 1)] {
                    levels.put_int(&format!("minecraft:{enchantment}"), level);
                }
                let mut components = NbtCompound::new();
                components.put("minecraft:enchantments", NbtTag::Compound(levels));
                bow.put("components", NbtTag::Compound(components));
                let mut equipment = NbtCompound::new();
                equipment.put("mainhand", NbtTag::Compound(bow));
                nbt.put("equipment", NbtTag::Compound(equipment));
                let mut drops = NbtCompound::new();
                drops.put_float("mainhand", 0.5);
                nbt.put("drop_chances", NbtTag::Compound(drops));
                nbt.put_bool("LeftHanded", random.next_f32() < 0.05);
                world.add_entity(nbt);
                true
            }
            Self::ShulkerMob => {
                let below = Vector3::new(at.x, at.y - 1, at.z);
                let mut face = BlockDirection::Up;
                for direction in ALL {
                    if state(world, below).is_air() && state(world, step(below, direction, 1)).can_occlude() {
                        face = direction;
                        break;
                    }
                }
                let mut nbt = mob("minecraft:shulker", x, y - 1.0, z);
                nbt.put_byte("AttachFace", face as i8);
                world.add_entity(nbt);
                true
            }
            Self::DrownedWithArmor => {
                if !water_fluid(state(world, at)) {
                    return false;
                }
                let mut nbt = mob("minecraft:drowned", x, y - 1.0, z);
                let mut equipment = NbtCompound::new();
                if random.next_f32() < 0.45 {
                    enchant_roll(random, 0.25);
                    equipment.put("mainhand", NbtTag::Compound(item("minecraft:stone_sword")));
                    let mut drops = NbtCompound::new();
                    drops.put_float("mainhand", 0.4);
                    nbt.put("drop_chances", NbtTag::Compound(drops));
                    nbt.put_bool("LeftHanded", random.next_f32() < 0.05);
                }
                // The armor draws from the level's own random, not the feature's.
                let mut level = RandomGenerator::Legacy(LegacyRand::from_seed(origin.as_long() as u64));
                for (slot, piece) in ARMOR_SLOTS.into_iter().zip(["helmet", "chestplate", "leggings", "boots"]) {
                    if level.next_f32() < 0.4 {
                        let metal = if level.next_f32() < 0.2 { "iron" } else { "chainmail" };
                        equipment.put(slot, NbtTag::Compound(item(&format!("minecraft:{metal}_{piece}"))));
                    }
                }
                if !equipment.child_tags.is_empty() {
                    nbt.put("equipment", NbtTag::Compound(equipment));
                }
                world.add_entity(nbt);
                true
            }
            Self::PostProcessConnectingBlocks => {
                for (dx, dz) in [(-1, 0), (0, -1), (0, 1), (1, 0)] {
                    for dy in [0, -1, -2] {
                        let pos = Vector3::new(at.x + dx, at.y + dy, at.z + dz);
                        let incoming = state(world, pos);
                        let chunk = (pos.x >> 4, pos.z >> 4);
                        if tagged(incoming, "minecraft:fences") {
                            connect_block(world, pos, chunk, incoming);
                        } else if tagged(incoming, "minecraft:walls") {
                            connect_wall(world, pos, chunk, incoming);
                        }
                    }
                }
                true
            }
            Self::Breakage(chance) => breakage(world, random, at, *chance),
            Self::Coral(shape, corals) => corals.place(world, random, at, *shape),
            Self::UnderwaterBlockPile(provider) => block_pile(world, random, at, provider),
            Self::OceanTemperature { warm, cold } => ocean_temperature(world, random, origin, warm, cold),
        }
    }
}

/// `WallBlock.connectsTo`: walls, bars and panes, a gate across, or a sturdy face that is no
/// exception.
fn wall_connects(neighbour: &BlockState, direction: BlockDirection) -> bool {
    let name = block_of(neighbour).name;
    if tagged(neighbour, "minecraft:walls") || name == "iron_bars" || name.ends_with("glass_pane") {
        return true;
    }
    if tagged(neighbour, "minecraft:fence_gates") {
        let facing = pairs(neighbour).iter().find(|(key, _)| *key == "facing").map(|(_, value)| *value);
        let gate_x = matches!(facing, Some("east" | "west"));
        return gate_x != matches!(direction, BlockDirection::East | BlockDirection::West);
    }
    let exception = tagged(neighbour, "minecraft:leaves")
        || tagged(neighbour, "minecraft:shulker_boxes")
        || matches!(name, "barrier" | "carved_pumpkin" | "jack_o_lantern" | "melon" | "pumpkin");
    !exception && neighbour.is_side_solid(opposite(direction))
}

/// `placeConnectBlock` for a wall: its sides and post as `updateShape` gives them, never across
/// the chunk.
// shortcut: a side is tall when the block above has a solid bottom face; vanilla tests the
// shape above against the side's box.
fn connect_wall(world: &mut dyn FeatureWorld, pos: Vector3<i32>, chunk: (i32, i32), incoming: &'static BlockState) {
    let above = state(world, step(pos, BlockDirection::Up, 1));
    let covered = above.is_side_solid(BlockDirection::Down);
    let mut placed = block_of(incoming).default_state;
    // `updateShape` runs over the directions in order, the last east; each recomputes the post
    // from the sides so far, and a side across the chunk is then set to none.
    let mut sides = [("north", "none"), ("east", "none"), ("south", "none"), ("west", "none")];
    let mut east_raw = "none";
    for (i, direction) in HORIZONTAL.into_iter().enumerate() {
        let side = step(pos, direction, 1);
        let across = (side.x >> 4, side.z >> 4) != chunk;
        let connected = if wall_connects(state(world, side), direction) {
            if covered { "tall" } else { "low" }
        } else {
            "none"
        };
        if direction == BlockDirection::East {
            east_raw = connected;
        }
        sides[i].1 = if across { "none" } else { connected };
        placed = with(placed, sides[i].0, sides[i].1);
    }
    let (north, east, south, west) = (sides[0].1, east_raw, sides[2].1, sides[3].1);
    let none = |side: &str| side == "none";
    let above_post = tagged(above, "minecraft:walls") && pairs(above).iter().any(|(key, value)| *key == "up" && *value == "true");
    let up = above_post
        || (none(north) && none(south) && none(west) && none(east))
        || none(north) != none(south)
        || none(west) != none(east)
        || !((north == "tall" && south == "tall") || (east == "tall" && west == "tall"))
            && (tagged(above, "minecraft:wall_post_override") || covered);
    placed = with(placed, "up", if up { "true" } else { "false" });
    if pairs(placed).iter().any(|(key, _)| *key == "waterlogged") {
        let water = pairs(incoming).iter().any(|(key, value)| *key == "waterlogged" && *value == "true");
        placed = with(placed, "waterlogged", if water { "true" } else { "false" });
    }
    world.set_block_state(&pos, placed);
}

fn fortress_block(state: &BlockState) -> bool {
    let name = block_of(state).name;
    tagged(state, "minecraft:base_stone_overworld")
        || tagged(state, "minecraft:stone_bricks")
        || tagged(state, "minecraft:dirt")
        || tagged(state, "minecraft:flower_pots")
        || matches!(
            name,
            "infested_chiseled_stone_bricks"
                | "infested_cracked_stone_bricks"
                | "infested_stone_bricks"
                | "infested_mossy_stone_bricks"
                | "iron_bars"
                | "gravel"
                | "suspicious_gravel"
        )
}

fn plant(state: &BlockState) -> bool {
    tagged(state, "minecraft:replaceable_by_trees") || tagged(state, "minecraft:flowers")
}

/// `StructureBreakage`: an ore-like vein of air (water under the sea) through the structure's
/// blocks, with the plants and vines it leaves hanging.
fn breakage(world: &mut dyn FeatureWorld, random: &mut RandomGenerator, origin: Vector3<i32>, chance: f32) -> bool {
    if random.next_f32() >= chance {
        return true;
    }
    let mut cursor = Vector3::new(origin.x + random.next_bounded_i32(7) - 3, origin.y, origin.z + random.next_bounded_i32(7) - 3);
    let mut find = |world: &dyn FeatureWorld, cursor: &mut Vector3<i32>, dy: i32| {
        for _ in 0..=5 {
            if fortress_block(state(world, *cursor)) {
                return true;
            }
            cursor.y += dy;
        }
        false
    };
    let mut found = find(world, &mut cursor, 1);
    if !found {
        cursor.y -= 5;
        found = find(world, &mut cursor, -1);
    }
    if !found {
        return false;
    }
    cursor.y += 2;
    let angle = random.next_f32() * std::f32::consts::PI;
    let spread = 3.0_f32;
    let (sin, cos) = (pumpkin_util::math::sin(angle), pumpkin_util::math::cos(angle));
    // `int + float` is a float in Java.
    let start_x = f64::from(cursor.x as f32 + sin * spread);
    let end_x = f64::from(cursor.x as f32 - sin * spread);
    let start_z = f64::from(cursor.z as f32 + cos * spread);
    let end_z = f64::from(cursor.z as f32 - cos * spread);
    let start_y = f64::from(cursor.y + random.next_bounded_i32(3) - 2);
    let end_y = f64::from(cursor.y + random.next_bounded_i32(3) - 2);
    let (x0, y0, z0) = (cursor.x - 3 - 2, cursor.y - 4, cursor.z - 3 - 2);
    let size = 2 * (3 + 2);
    vein(world, random, [start_x, end_x, start_z, end_z, start_y, end_y], (x0, y0, z0), size, 8);
    true
}

#[allow(clippy::too_many_lines)]
fn vein(world: &mut dyn FeatureWorld, random: &mut RandomGenerator, ends: [f64; 6], (x0, y0, z0): (i32, i32, i32), size: i32, height: i32) {
    let [start_x, end_x, start_z, end_z, start_y, end_y] = ends;
    let mut filled = vec![false; (size * height * size) as usize];
    let mut ds = [0.0_f64; 96];
    let lerp = |f: f32, a: f64, b: f64| a + f64::from(f) * (b - a);
    for m in 0..24 {
        let f = m as f32 / 24.0;
        let r = random.next_f64() * 24.0 / 16.0;
        let l = (f64::from(pumpkin_util::math::sin(std::f32::consts::PI * f) + 1.0) * r + 1.0) / 2.0;
        ds[m * 4] = lerp(f, start_x, end_x);
        ds[m * 4 + 1] = lerp(f, start_y, end_y);
        ds[m * 4 + 2] = lerp(f, start_z, end_z);
        ds[m * 4 + 3] = l;
    }
    for a in 0..23 {
        if ds[a * 4 + 3] <= 0.0 {
            continue;
        }
        for b in a + 1..24 {
            if ds[b * 4 + 3] <= 0.0 {
                continue;
            }
            let (o, p, q, r) = (ds[a * 4] - ds[b * 4], ds[a * 4 + 1] - ds[b * 4 + 1], ds[a * 4 + 2] - ds[b * 4 + 2], ds[a * 4 + 3] - ds[b * 4 + 3]);
            if r * r > o * o + p * p + q * q {
                if r > 0.0 {
                    ds[b * 4 + 3] = -1.0;
                } else {
                    ds[a * 4 + 3] = -1.0;
                }
            }
        }
    }
    // shortcut: the Overworld's sea level; the mod's breakage is only in its jungle fortress.
    let sea_level = 63;
    let (min_y, top) = world.y_range();
    // `ChunkAccess.getMaxY`, the top block.
    let max_y = top - 1;
    let fill = |world: &mut dyn FeatureWorld, pos: Vector3<i32>, below: bool, cave: bool| {
        let block = if below {
            Block::WATER
        } else if cave {
            Block::CAVE_AIR
        } else {
            Block::AIR
        };
        world.set_block_state(&pos, block.default_state);
    };
    for m in 0..24 {
        let t = ds[m * 4 + 3];
        if t < 0.0 {
            continue;
        }
        let (u, v, w) = (ds[m * 4], ds[m * 4 + 1], ds[m * 4 + 2]);
        let min_x = ((u - t).floor() as i32).max(x0);
        let min_yy = ((v - t).floor() as i32).max(y0);
        let min_z = ((w - t).floor() as i32).max(z0);
        let max_x = ((u + t).floor() as i32).max(min_x);
        let max_yy = ((v + t).floor() as i32).max(min_yy);
        let max_z = ((w + t).floor() as i32).max(min_z);
        for gx in min_x..=max_x {
            let ah = (f64::from(gx) + 0.5 - u) / t;
            if ah * ah >= 1.0 {
                continue;
            }
            for gy in min_yy..=max_yy {
                let aj = (f64::from(gy) + 0.5 - v) / t;
                if ah * ah + aj * aj >= 1.0 {
                    continue;
                }
                for gz in min_z..=max_z {
                    let al = (f64::from(gz) + 0.5 - w) / t;
                    if ah * ah + aj * aj + al * al >= 1.0 {
                        continue;
                    }
                    let index = (gx - x0 + (gy - y0) * size + (gz - z0) * size * height) as usize;
                    if index >= filled.len() {
                        filled.resize(index + 1, false);
                    }
                    if filled[index] {
                        continue;
                    }
                    filled[index] = true;
                    let mut pos = Vector3::new(gx, gy, gz);
                    if !fortress_block(state(world, pos)) {
                        continue;
                    }
                    let mut below_sea = pos.y < sea_level;
                    if below_sea && bordering_air(world, pos) {
                        continue;
                    }
                    fill(world, pos, below_sea, true);
                    pos.y -= 1;
                    while pos.y > min_y && pos.y < max_y && plant(state(world, pos)) {
                        fill(world, pos, below_sea, true);
                        pos.y -= 1;
                    }
                    pos.y += 1;
                    let mut current = state(world, pos);
                    below_sea = pos.y < sea_level;
                    if tagged(current, "minecraft:flower_pots") {
                        fill(world, pos, below_sea, false);
                    } else {
                        while pos.y > min_y && pos.y < max_y && plant(current) {
                            fill(world, pos, below_sea, false);
                            pos.y += 1;
                            current = state(world, pos);
                            below_sea = pos.y < sea_level;
                        }
                    }
                    for direction in ALL {
                        if direction == BlockDirection::Up {
                            continue;
                        }
                        let mut side = step(pos, direction, 1);
                        let mut neighbour = state(world, side);
                        let face = name(opposite(direction));
                        if block_of(neighbour).name == "vine" && pairs(neighbour).iter().any(|(key, value)| *key == face && *value == "true") {
                            // As the mod has it, the loop tests the broken block's height.
                            while pos.y > min_y && pos.y < max_y && plant(neighbour) {
                                fill(world, side, below_sea, true);
                                side.y -= 1;
                                neighbour = state(world, side);
                            }
                        }
                    }
                }
            }
        }
    }
}

fn bordering_air(world: &dyn FeatureWorld, pos: Vector3<i32>) -> bool {
    ALL.into_iter().filter(|direction| *direction != BlockDirection::Up).any(|direction| state(world, step(pos, direction, 1)).is_air())
}

fn pick(blocks: &[&'static Block], random: &mut RandomGenerator) -> Option<&'static BlockState> {
    if blocks.is_empty() {
        return None;
    }
    Some(blocks[random.next_bounded_i32(blocks.len() as i32) as usize].default_state)
}

impl Corals {
    /// `ConfigurableCoral.placeStart`.
    fn place(&self, world: &mut dyn FeatureWorld, random: &mut RandomGenerator, origin: Vector3<i32>, shape: CoralShape) -> bool {
        let Some(main) = pick(&self.main, random) else {
            return false;
        };
        match shape {
            CoralShape::Tree => self.tree(world, random, origin, main),
            CoralShape::Mushroom => self.mushroom(world, random, origin, main),
            CoralShape::Claw => self.claw(world, random, origin, main),
        }
    }

    /// `placeCoralBlock`.
    fn block(&self, world: &mut dyn FeatureWorld, random: &mut RandomGenerator, pos: Vector3<i32>, main: &'static BlockState) -> bool {
        let above = step(pos, BlockDirection::Up, 1);
        let current = state(world, pos);
        if !((water_fluid(current) || tagged(current, "minecraft:corals") || tagged(current, "repurposed_structures:dead_corals"))
            && water_fluid(state(world, above)))
        {
            return false;
        }
        world.set_block_state(&pos, main);
        if random.next_f32() < 0.25 {
            let Some(floor) = pick(&self.floor, random) else {
                return false;
            };
            world.set_block_state(&above, floor);
        } else if random.next_f32() < 0.05 {
            let pickles = (random.next_bounded_i32(4) + 1).to_string();
            world.set_block_state(&above, with(Block::SEA_PICKLE.default_state, "pickles", &pickles));
        }
        for direction in HORIZONTAL {
            if random.next_f32() < 0.2 {
                let side = step(pos, direction, 1);
                if water_fluid(state(world, side)) {
                    let Some(mut wall) = pick(&self.wall, random) else {
                        return false;
                    };
                    if pairs(wall).iter().any(|(key, _)| *key == "facing") {
                        wall = with(wall, "facing", name(direction));
                    }
                    world.set_block_state(&side, wall);
                }
            }
        }
        true
    }

    fn tree(&self, world: &mut dyn FeatureWorld, random: &mut RandomGenerator, origin: Vector3<i32>, main: &'static BlockState) -> bool {
        let mut cursor = origin;
        let trunk = random.next_bounded_i32(3) + 1;
        for _ in 0..trunk {
            if !self.block(world, random, cursor, main) {
                return true;
            }
            cursor.y += 1;
        }
        let top = cursor;
        let branches = random.next_bounded_i32(3) + 2;
        let mut directions = HORIZONTAL;
        shuffle(&mut directions, random);
        for direction in directions.into_iter().take(branches as usize) {
            cursor = step(top, direction, 1);
            let length = random.next_bounded_i32(5) + 2;
            let mut since = 0;
            let mut n = 0;
            while n < length && self.block(world, random, cursor, main) {
                cursor.y += 1;
                if n == 0 || {
                    since += 1;
                    since >= 2 && random.next_f32() < 0.25
                } {
                    cursor = step(cursor, direction, 1);
                    since = 0;
                }
                n += 1;
            }
        }
        true
    }

    fn mushroom(&self, world: &mut dyn FeatureWorld, random: &mut RandomGenerator, origin: Vector3<i32>, main: &'static BlockState) -> bool {
        let i = random.next_bounded_i32(3) + 3;
        let j = random.next_bounded_i32(3) + 3;
        let k = random.next_bounded_i32(3) + 3;
        let l = random.next_bounded_i32(3) + 1;
        for m in 0..=j {
            for n in 0..=i {
                for o in 0..=k {
                    let pos = Vector3::new(m + origin.x, n + origin.y - l, o + origin.z);
                    let edge = |a: i32, max_a: i32| a == 0 || a == max_a;
                    if (!edge(m, j) || !edge(n, i))
                        && (!edge(o, k) || !edge(n, i))
                        && (!edge(m, j) || !edge(o, k))
                        && (edge(m, j) || edge(n, i) || edge(o, k))
                        && random.next_f32() >= 0.1
                    {
                        self.block(world, random, pos, main);
                    }
                }
            }
        }
        true
    }

    fn claw(&self, world: &mut dyn FeatureWorld, random: &mut RandomGenerator, origin: Vector3<i32>, main: &'static BlockState) -> bool {
        if !self.block(world, random, origin, main) {
            return false;
        }
        let direction = HORIZONTAL[random.next_bounded_i32(4) as usize];
        let count = random.next_bounded_i32(2) + 2;
        let mut arms = [direction, clockwise(direction), opposite(clockwise(direction))];
        shuffle(&mut arms, random);
        for arm in arms.into_iter().take(count as usize) {
            let mut cursor = step(origin, arm, 1);
            let length = random.next_bounded_i32(2) + 1;
            let (grow, reach) = if arm == direction {
                (direction, random.next_bounded_i32(3) + 2)
            } else {
                cursor.y += 1;
                let grow = [arm, BlockDirection::Up][random.next_bounded_i32(2) as usize];
                (grow, random.next_bounded_i32(3) + 3)
            };
            let mut l = 0;
            while l < length && self.block(world, random, cursor, main) {
                cursor = step(cursor, grow, 1);
                l += 1;
            }
            cursor = step(cursor, opposite(grow), 1);
            cursor.y += 1;
            for _ in 0..reach {
                cursor = step(cursor, direction, 1);
                if !self.block(world, random, cursor, main) {
                    break;
                }
                if random.next_f32() < 0.25 {
                    cursor.y += 1;
                }
            }
        }
        true
    }
}

/// `UnderwaterBlockPileFeature`.
fn block_pile(world: &mut dyn FeatureWorld, random: &mut RandomGenerator, origin: Vector3<i32>, provider: &BlockStateProvider) -> bool {
    if origin.y < world.y_range().0 + 5 {
        return false;
    }
    let i = 2 + random.next_bounded_i32(2);
    let j = 2 + random.next_bounded_i32(2);
    // `BlockPos.betweenClosed` walks x, then y, then z.
    for dz in -j..=j {
        for dy in 0..=1 {
            for dx in -i..=i {
                let pos = Vector3::new(origin.x + dx, origin.y + dy, origin.z + dz);
                let (ox, oz) = (dx, dz);
                if (ox * ox + oz * oz) as f32 <= random.next_f32() * 10.0 - random.next_f32() * 6.0 || random.next_f32() < 0.031 {
                    pile_block(world, random, pos, provider);
                }
            }
        }
    }
    true
}

fn pile_block(world: &mut dyn FeatureWorld, random: &mut RandomGenerator, pos: Vector3<i32>, provider: &BlockStateProvider) {
    let current = state(world, pos);
    let water = water_fluid(current) && !has_fluid_other(current);
    if !(current.is_air() || water) {
        return;
    }
    let below = state(world, Vector3::new(pos.x, pos.y - 1, pos.z));
    let supported = if block_of(below).name == "dirt_path" { random.next_bool() } else { below.is_side_solid(BlockDirection::Up) };
    if !supported {
        return;
    }
    let Some(mut placed) = provider.get_for_bonemeal(random, BlockPos(pos)) else {
        return;
    };
    if water && let Some(waterlogged) = placed.set_waterlogged(true) {
        placed = waterlogged;
    }
    world.set_block_state(&pos, placed);
}

/// Lava and other fluids are not water for `isWaterAt`.
fn has_fluid_other(state: &BlockState) -> bool {
    has_fluid(state) && block_of(state).id == Block::LAVA.id
}

/// `OceanTemperatureRandomSelector`: the random reseeded with the position, then a warm or
/// cold feature by the biome's name and temperature.
fn ocean_temperature(
    world: &mut dyn FeatureWorld,
    random: &mut RandomGenerator,
    origin: BlockPos,
    warm: &[PlacedFeatureWrapper],
    cold: &[PlacedFeatureWrapper],
) -> bool {
    let seed = origin.as_long().wrapping_mul(origin.as_long()) as u64;
    *random = match random {
        RandomGenerator::Xoroshiro(_) => RandomGenerator::Xoroshiro(Xoroshiro::from_seed(seed)),
        RandomGenerator::Worldgen(_) => RandomGenerator::Worldgen(WorldgenRandom::from_seed(seed)),
        RandomGenerator::Legacy(_) => RandomGenerator::Legacy(LegacyRand::from_seed(seed)),
    };
    let biome = world.biome(&origin.0);
    let temperature = biome.weather.base_temperature();
    let (namespace, path) = biome.registry_id.split_once(':').unwrap_or(("minecraft", biome.registry_id));
    let vanilla = namespace == "minecraft";
    let named = |words: &[&str]| words.iter().any(|word| path.contains(word));
    let warm_named = named(&["hot", "tropic", "warm", "cold", "chilly", "frozen", "snow", "ice", "frost"])
        && (vanilla || !(0.5..0.9).contains(&temperature));
    let set = if warm_named {
        if !named(&["cold", "chilly"]) && (vanilla || !(0.0..0.5).contains(&temperature)) {
            if !named(&["frozen", "snow", "ice", "frost"]) && (vanilla || temperature >= 0.0) { warm } else { cold }
        } else {
            cold
        }
    } else if random.next_f32() < 0.5 {
        cold
    } else {
        warm
    };
    if set.is_empty() {
        return false;
    }
    let feature = &set[random.next_bounded_i32(set.len() as i32) as usize];
    world.place_feature(feature, random, origin)
}

//! Repurposed Structures 7.8.4's two jigsaw structure types, which the host runs natively for the
//! pinned JAR: `GenericJigsawStructure` and `GenericNetherJigsawStructure`, their spawning checks,
//! burying and land search, and the `PieceLimitedJigsawManager` that assembles them with the
//! piece counts of its `rs_pieces_spawn_counts` data. Ported from its 7.8.4 sources (LGPL-3.0).

use pumpkin_data::{Block, Rotation};
use pumpkin_hybrid_compat::worldgen::jigsaw_structure::{
    BuryingType, LandSearch, LiquidSettings as Liquid, RepurposedJigsaw, SurfaceHeightmap,
};
use pumpkin_util::{
    math::{block_box::BlockBox, position::BlockPos},
    random::{RandomGenerator, RandomImpl},
};
use pumpkin_world::generation::structure::{
    CustomGenerator,
    piece::StructurePieceType,
    structures::{
        StructureGeneratorContext, StructurePiece, StructurePiecesCollector,
        StructurePosition, create_chunk_random,
        jigsaw::{
            JigsawBlock, JigsawJointType, JigsawJunction, JigsawProjection, PoolElement,
            PoolElementKind, PoolElementStructurePiece, TemplatePool,
        },
        jigsaw_placement::LiquidSettings,
    },
};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, OnceLock},
};

/// A structure's piece counts: the pieces it must have, with the depth they may start at, and
/// the most of each it may have.
#[derive(Default)]
struct Counts {
    /// In the order of Java's `HashMap` copy that `Assembler` iterates.
    required: Vec<(String, i32, i32)>,
    maximum: HashMap<String, i32>,
}

static COUNTS: OnceLock<HashMap<String, Counts>> = OnceLock::new();
/// The templates of `legacy_ocean_bottom_single_pool_element`s: none of Repurposed Structures'
/// is also in another element type.
static OCEAN_BOTTOM: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// `String.hashCode`.
fn java_hash(text: &str) -> i32 {
    text.encode_utf16()
        .fold(0_i32, |hash, unit| hash.wrapping_mul(31).wrapping_add(i32::from(unit)))
}

/// `Identifier.hashCode`, spread as `HashMap.hash` does.
fn bucket_hash(id: &str) -> u32 {
    let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
    let hash = java_hash(namespace).wrapping_mul(31).wrapping_add(java_hash(path)) as u32;
    hash ^ (hash >> 16)
}

/// The iteration order of a `HashMap` built by `put`s in `keys`' order, then copied with
/// `new HashMap<>(map)`: buckets of the copy's table, ties in the source's order.
fn java_hash_map_order(keys: Vec<String>) -> Vec<String> {
    let count = keys.len();
    // The source's capacity: 16, doubled when a put passes three quarters of it.
    let mut source = 16_u32;
    while count as f32 > source as f32 * 0.75 {
        source *= 2;
    }
    let mut ordered: Vec<(u32, usize, String)> = keys
        .into_iter()
        .enumerate()
        .map(|(index, key)| (bucket_hash(&key) & (source - 1), index, key))
        .collect();
    ordered.sort_by_key(|(bucket, index, _)| (*bucket, *index));
    // `HashMap(Map)`: `tableSizeFor((int) (size / 0.75f + 1))`.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let target = ((count as f32 / 0.75 + 1.0) as u32).next_power_of_two();
    let mut copied: Vec<(u32, usize, String)> = ordered
        .into_iter()
        .enumerate()
        .map(|(index, (_, _, key))| (bucket_hash(&key) & (target - 1), index, key))
        .collect();
    copied.sort_by_key(|(bucket, index, _)| (*bucket, *index));
    copied.into_iter().map(|(_, _, key)| key).collect()
}

/// Loads the `rs_pieces_spawn_counts` of the JARs with structures, as its data manager: one
/// list per target structure, the last file read winning.
pub(super) fn install<'a>(jars: impl Iterator<Item = &'a std::path::Path>) -> pumpkin_hybrid_compat::Result<()> {
    let mut counts = HashMap::new();
    for jar in jars {
    for (path, text) in pumpkin_hybrid_compat::aot::dusk_config::read_data_json(jar, "rs_pieces_spawn_counts")? {
        let json: serde_json::Value = serde_json::from_str(&text)?;
        let target = json["target_structure"].as_str().ok_or("rs_pieces_spawn_counts sin target_structure")?;
        let mut entry = Counts::default();
        let mut required = Vec::new();
        let mut minimum: HashMap<String, (i32, i32)> = HashMap::new();
        for piece in json["pieces_spawn_counts"].as_array().ok_or("rs_pieces_spawn_counts sin piezas")? {
            let name = piece["nbt_piece_name"].as_str().ok_or("pieza sin nbt_piece_name")?.to_owned();
            let always = piece["always_spawn_this_many"].as_i64().map(|value| value as i32);
            let never = piece["never_spawn_more_than_this_many"].as_i64().map(|value| value as i32);
            if piece.get("condition").is_some() {
                return Err(format!("{path}: condición de pieza sin modelo").into());
            }
            if let (Some(always), Some(never)) = (always, never)
                && always > never
            {
                return Err(format!("{path}: {name} con alwaysSpawnThisMany mayor").into());
            }
            if let Some(always) = always {
                let distance = piece["minimum_distance_from_center_piece"].as_i64().unwrap_or(0) as i32;
                if minimum.insert(name.clone(), (always, distance)).is_none() {
                    required.push(name.clone());
                }
            }
            if let Some(never) = never {
                entry.maximum.insert(name, never);
            }
        }
        entry.required = java_hash_map_order(required)
            .into_iter()
            .map(|name| {
                let (always, distance) = minimum[&name];
                (name, always, distance)
            })
            .collect();
        counts.insert(target.to_owned(), entry);
    }
    }
    COUNTS.set(counts).map_err(|_| "Repurposed Structures ya está instalado")?;
    Ok(())
}

/// Marks `template` as a `legacy_ocean_bottom_single_pool_element`'s.
pub(super) fn mark_ocean_bottom(template: &str) {
    OCEAN_BOTTOM
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get_or_insert_with(HashSet::new)
        .insert(template.to_owned());
}

fn ocean_bottom(element: &Arc<PoolElement>) -> bool {
    template_of(element).is_some_and(|template| {
        OCEAN_BOTTOM
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .is_some_and(|all| all.contains(template))
    })
}

/// `LocateCommandMixin`, when Repurposed Structures is loaded: a search for a structure of its
/// `larger_locate_search` tag goes out 2000 regions instead of 100.
pub(super) fn widen_locate(members: HashSet<String>) -> pumpkin_hybrid_compat::Result<()> {
    let folder = std::env::current_dir()?.join("mods");
    if !pumpkin_hybrid_compat::jar_reader::fabric_mod_ids(&folder).contains("repurposed_structures") {
        return Ok(());
    }
    pumpkin_core::command::commands::install_search_radius(Box::new(move |keys| {
        keys.iter()
            .any(|key| {
                let name = key.to_name();
                members.contains(name) || members.contains(&format!("minecraft:{name}"))
            })
            .then_some(2000)
    }))?;
    Ok(())
}

/// Which of its jigsaw structure types a structure is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Generic,
    Nether,
    Mineshaft,
    /// `CityNetherStructure`: the generic structure with open air around its chunk.
    CityNether,
    /// `ShipwreckNetherStructure`: the generic structure in open air or lava.
    ShipwreckNether,
    /// `StrongholdEndStructure`: the generic structure on thick land.
    StrongholdEnd,
    /// `MineshaftEndStructure`: started inside an End island.
    MineshaftEnd,
}

/// A Repurposed Structures jigsaw structure, as registered.
pub(super) struct Definition {
    pub id: String,
    pub nether: bool,
    pub mineshaft: bool,
    pub kind: Kind,
    pub structure: RepurposedJigsaw,
    /// The start height, sampled as vanilla's `HeightProvider`.
    pub start_height: pumpkin_data::structures::HeightProvider,
}

pub(super) fn generator(definition: Definition) -> CustomGenerator {
    let definition = Arc::new(definition);
    Box::new(move |mut context, valid_biome| find(&definition, &mut context, valid_biome))
}

#[derive(Clone, Copy)]
pub(super) enum Heightmap {
    WorldSurfaceWg,
    OceanFloorWg,
}

fn heightmap(map: Option<SurfaceHeightmap>) -> Option<Heightmap> {
    map.map(|map| match map {
        SurfaceHeightmap::OceanFloor | SurfaceHeightmap::OceanFloorWg => Heightmap::OceanFloorWg,
        SurfaceHeightmap::WorldSurface | SurfaceHeightmap::WorldSurfaceWg => Heightmap::WorldSurfaceWg,
    })
}

fn is_ocean_floor(map: Heightmap) -> bool {
    matches!(map, Heightmap::OceanFloorWg)
}

/// `GeneralUtils.getCachedFreeHeight`: `ChunkGenerator.getFirstFreeHeight`.
pub(super) fn free_height(context: &mut StructureGeneratorContext<'_>, x: i32, z: i32, map: Heightmap) -> i32 {
    let Some(sampler) = context.height_sampler.as_deref_mut() else {
        return context.sea_level;
    };
    match map {
        Heightmap::WorldSurfaceWg => sampler.estimate_height(x, z),
        // The engine's ocean floor estimate is the highest occupied block.
        Heightmap::OceanFloorWg => sampler.estimate_ocean_floor_height(x, z) + 1,
    }
}

fn column_block(context: &mut StructureGeneratorContext<'_>, x: i32, z: i32, y: i32) -> &'static pumpkin_data::BlockState {
    context
        .height_sampler
        .as_deref_mut()
        .and_then(|sampler| sampler.sample_column_block(x, z, y))
        .unwrap_or(Block::AIR.default_state)
}

/// `getMaxTerrainLimit`: the generator's bottom plus its depth.
fn max_terrain(context: &StructureGeneratorContext<'_>) -> i32 {
    context.min_y + i32::from(context.height)
}

/// `BoundingBox.getCenter`.
fn center(bounds: &BlockBox) -> (i32, i32, i32) {
    (
        bounds.min.x + (bounds.max.x - bounds.min.x + 1) / 2,
        bounds.min.y + (bounds.max.y - bounds.min.y + 1) / 2,
        bounds.min.z + (bounds.max.z - bounds.min.z + 1) / 2,
    )
}

/// `extraSpawningChecks`.
fn spawning_checks(
    definition: &RepurposedJigsaw,
    context: &mut StructureGeneratorContext<'_>,
    valid_biome: &mut dyn FnMut(BlockPos) -> bool,
    start: BlockPos,
) -> bool {
    let map = heightmap(definition.project_start_to_heightmap);
    let (chunk_x, chunk_z) = (context.chunk_x, context.chunk_z);
    if let Some(radius) = definition.valid_biome_radius_check {
        let mut section_y = start.0.y;
        if let Some(map) = map {
            section_y += free_height(context, start.0.x + 7, start.0.z + 7, map) - 1;
        }
        // `QuartPos.fromBlock`, then back to a block the biome test reads the same quart of.
        let quart_y = section_y >> 2;
        for x in chunk_x - radius..=chunk_x + radius {
            for z in chunk_z - radius..=chunk_z + radius {
                if !valid_biome(BlockPos::new(x << 4, quart_y << 2, z << 4)) {
                    return false;
                }
            }
        }
    }
    if definition.cannot_spawn_in_liquid {
        // The loop of `extraSpawningChecks` ends at the column's block above the bottom.
        let block = column_block(context, (chunk_x << 4) + 7, (chunk_z << 4) + 7, context.min_y + 1);
        let id = Block::from_state_id(block.id).id;
        if id == Block::WATER.id || id == Block::LAVA.id {
            return false;
        }
    }
    let allowance = definition.y_allowance;
    if let Some(radius) = definition.terrain_height_radius_check
        && (definition.allowed_terrain_height_range.is_some()
            || allowance.is_some_and(|allowance| allowance.min_y_allowed.is_some()))
    {
        let (mut highest, mut lowest) = (i32::MIN, i32::MAX);
        for x in chunk_x - radius..=chunk_x + radius {
            for z in chunk_z - radius..=chunk_z + radius {
                let height = free_height(context, (x << 4) + 7, (z << 4) + 7, map.unwrap_or(Heightmap::WorldSurfaceWg));
                highest = highest.max(height);
                lowest = lowest.min(height);
                if let Some(allowance) = allowance {
                    if allowance.min_y_allowed.is_some_and(|min| lowest < min)
                        || allowance.max_y_allowed.is_some_and(|max| lowest > max)
                    {
                        return false;
                    }
                }
            }
        }
        if definition.allowed_terrain_height_range.is_some_and(|range| highest - lowest > range) {
            return false;
        }
    }
    true
}

fn find(
    definition: &Definition,
    context: &mut StructureGeneratorContext<'_>,
    valid_biome: &mut dyn FnMut(BlockPos) -> bool,
) -> Option<StructurePosition> {
    let structure = &definition.structure;
    if definition.kind == Kind::MineshaftEnd {
        return mineshaft_end(definition, context, valid_biome);
    }
    let offset_y = definition.start_height.get(&mut context.random, context.min_y as i16, context.height, context.sea_level);
    let start = BlockPos::new(context.chunk_x << 4, offset_y, context.chunk_z << 4);
    if !definition.nether && !spawning_checks(structure, context, valid_biome, start) {
        return None;
    }
    if !extra_checks(definition.kind, context, start) {
        return None;
    }
    if definition.nether && !nether_checks(structure, context, valid_biome, start) {
        return None;
    }
    let allowance = structure.y_allowance;
    let top = allowance.and_then(|allowance| allowance.max_y_allowed).unwrap_or(i32::MAX);
    let bottom = allowance.and_then(|allowance| allowance.min_y_allowed).unwrap_or(i32::MIN);
    assemble(definition, context, valid_biome, start, offset_y, (top, bottom))
}

/// `MineshaftEndStructure.findGenerationPoint`: with a minimum thickness, the start is a random
/// height in the island under the chunk corner, and the pieces stay between its bottom and ten
/// blocks under its top.
fn mineshaft_end(
    definition: &Definition,
    context: &mut StructureGeneratorContext<'_>,
    valid_biome: &mut dyn FnMut(BlockPos) -> bool,
) -> Option<StructurePosition> {
    let (x, z) = (context.chunk_x << 4, context.chunk_z << 4);
    let Some(minimum) = definition.structure.min_island_thickness_allowed else {
        return assemble(definition, context, valid_biome, BlockPos::new(x, 35, z), 35, (53, 15));
    };
    let mut land = i32::MAX;
    for distance in [60, 30] {
        for (dx, dz) in [(0, -1), (1, 0), (0, 1), (-1, 0)] {
            land = land.min(free_height(context, x + dx * distance, z + dz * distance, Heightmap::WorldSurfaceWg) - 1);
            if land - context.min_y < minimum {
                return None;
            }
        }
    }
    // `analyzeLand`, which never sets the thickness: it stays `Integer.MAX_VALUE` over an island.
    let (min_y, mut y) = (context.min_y, context.min_y + max_terrain(context));
    let (mut top, mut bottom, mut thickness, mut inside) = (i32::MAX, i32::MIN, i32::MAX, false);
    while y >= min_y {
        let air = column_block(context, x, z, y).is_air();
        if !air && !inside {
            inside = true;
            top = top.min(y);
        } else if (air && inside) || y == min_y {
            bottom = bottom.max(y);
            break;
        }
        y -= 1;
    }
    if !inside {
        (top, bottom, thickness) = (0, 0, 0);
    }
    if thickness < minimum {
        return None;
    }
    let mut random = create_chunk_random(context.seed, context.chunk_x, context.chunk_z);
    let start_y = random.next_bounded_i32((thickness - minimum + 1).max(1)).wrapping_add(bottom).wrapping_add(minimum / 2);
    let max_y = top - 10;
    let min_y = if max_y - bottom <= 10 { max_y - 10 } else { bottom };
    assemble(definition, context, valid_biome, BlockPos::new(x, start_y, z), start_y, (max_y, min_y))
}

/// The `extraSpawningChecks` of the generic structure's subclasses, after its own.
fn extra_checks(kind: Kind, context: &mut StructureGeneratorContext<'_>, start: BlockPos) -> bool {
    let (x, y, z) = (start.0.x, start.0.y, start.0.z);
    match kind {
        Kind::CityNether => {
            let top = max_terrain(context).min(context.sea_level + 45);
            for chunk_x in context.chunk_x - 1..=context.chunk_x + 1 {
                for chunk_z in context.chunk_z - 1..=context.chunk_z + 1 {
                    if chunk_x == context.chunk_x && chunk_z == context.chunk_z {
                        continue;
                    }
                    for y in context.sea_level + 20..top {
                        if !column_block(context, chunk_x << 4, chunk_z << 4, y).is_air() {
                            return false;
                        }
                    }
                }
            }
            true
        }
        Kind::ShipwreckNether => {
            for dx in (-16..=16).step_by(8) {
                for dz in (-16..=16).step_by(8) {
                    for dy in (0..=30).step_by(5) {
                        let block = column_block(context, x + dx, z + dz, y + dy);
                        let id = Block::from_state_id(block.id).id;
                        let fluid = block.is_waterlogged() || id == Block::WATER.id || id == Block::LAVA.id || id == Block::BUBBLE_COLUMN.id;
                        if !block.is_air() && !fluid {
                            return false;
                        }
                    }
                }
            }
            true
        }
        Kind::StrongholdEnd => {
            let minimum = max_terrain(context).min(context.min_y + 45);
            let mut land = i32::MAX;
            for distance in [70, 35] {
                for (dx, dz) in [(0, -1), (1, 0), (0, 1), (-1, 0)] {
                    land = land.min(free_height(context, x + dx * distance, z + dz * distance, Heightmap::WorldSurfaceWg)) - 1;
                    if land < minimum {
                        return false;
                    }
                }
            }
            land = land.min(free_height(context, x, z, Heightmap::WorldSurfaceWg)) - 1;
            land >= minimum
        }
        Kind::Generic | Kind::Nether | Kind::Mineshaft | Kind::MineshaftEnd => true,
    }
}

/// The Nether structure's codec has only the biome radius and the liquid checks.
fn nether_checks(
    definition: &RepurposedJigsaw,
    context: &mut StructureGeneratorContext<'_>,
    valid_biome: &mut dyn FnMut(BlockPos) -> bool,
    start: BlockPos,
) -> bool {
    spawning_checks(definition, context, valid_biome, start)
}

fn liquid(definition: &RepurposedJigsaw) -> LiquidSettings {
    match definition.liquid_settings {
        Some(Liquid::IgnoreWaterlogging) => LiquidSettings::IgnoreWaterlogDone,
        _ => LiquidSettings::ApplyWaterlog,
    }
}

pub(super) fn new_piece(
    element: &Arc<PoolElement>,
    pos: BlockPos,
    ground_level_delta: i32,
    rotation: Rotation,
    bounding_box: BlockBox,
    liquid: LiquidSettings,
) -> PoolElementStructurePiece {
    PoolElementStructurePiece {
        piece: StructurePiece::new(StructurePieceType::Jigsaw, bounding_box, 0),
        projection: element.projection,
        element: Arc::clone(element),
        pos,
        rotation,
        mirror: pumpkin_data::Mirror::None,
        jigsaw_blocks: Vec::new(),
        junctions: Vec::new(),
        ground_level_delta,
        liquid_settings: liquid,
    }
}

/// `StructurePiece.move`, which leaves the junctions.
fn move_piece(piece: &mut PoolElementStructurePiece, x: i32, y: i32, z: i32) {
    piece.piece.bounding_box.move_pos(x, y, z);
    piece.pos = piece.pos.add(x, y, z);
}

/// `GeneralUtils.movePieceProperly`: the junctions move too.
pub(super) fn move_properly(piece: &mut PoolElementStructurePiece, x: i32, y: i32, z: i32) {
    move_piece(piece, x, y, z);
    for junction in &mut piece.junctions {
        junction.source_x += x;
        junction.source_ground_y += y;
        junction.source_z += z;
    }
}

fn template_of(element: &PoolElement) -> Option<&str> {
    match &element.kind {
        PoolElementKind::Single { template, .. } => Some(template),
        _ => None,
    }
}

/// `PieceLimitedJigsawManager.assembleJigsawStructure`, then the structure's
/// `postLayoutAdjustments`.
fn assemble(
    definition: &Definition,
    context: &mut StructureGeneratorContext<'_>,
    valid_biome: &mut dyn FnMut(BlockPos) -> bool,
    start: BlockPos,
    offset_y: i32,
    (max_y, min_y): (i32, i32),
) -> Option<StructurePosition> {
    let structure = &definition.structure;
    let mut random = create_chunk_random(context.seed, context.chunk_x, context.chunk_z);
    let rotation = Rotation::from_index(random.next_bounded_i32(4) as u8);
    let pool = TemplatePool::discover(&structure.start_pool)?;
    if pool.elements().is_empty() {
        tracing::warn!("Repurposed Structures: Empty or nonexistent start pool in structure: {}", definition.id);
        return None;
    }
    let element = pool.get_random_element(&mut random);
    if element.is_empty() {
        return None;
    }
    let liquid = liquid(structure);
    let bounds = element.get_bounding_box(start, rotation);
    let mut start_piece = new_piece(&element, start, element.get_ground_level_delta(), rotation, bounds, liquid);
    let (center_x, _, center_z) = (
        (bounds.max.x + bounds.min.x) / 2,
        0,
        (bounds.max.z + bounds.min.z) / 2,
    );
    let map = heightmap(structure.project_start_to_heightmap);
    let center_y = map.map_or(start.0.y, |map| start.0.y + free_height(context, center_x, center_z, map));
    if map.is_some() && (center_y > max_y || center_y < min_y) {
        return None;
    }
    let adjustment = bounds.min.y + start_piece.ground_level_delta;
    move_piece(&mut start_piece, 0, center_y - adjustment, 0);
    if !valid_biome(BlockPos::new(center_x, center_y, center_z)) {
        return None;
    }
    // The start's box after the move, which every attempt's octree starts from.
    let start_bounds = start_piece.piece.bounding_box;
    let counts = COUNTS.get().and_then(|all| all.get(&definition.id));
    let required = counts.map(|counts| counts.required.as_slice());
    let run_once = required.is_none_or(<[_]>::is_empty);
    let maximum = counts.map(|counts| counts.maximum.clone()).unwrap_or_default();
    let burying = structure.burying_type;
    let mut components: Vec<PoolElementStructurePiece> = Vec::new();
    let mut attempts = 0;
    loop {
        if !run_once && attempts > 0 && !missing(&components, required.unwrap_or_default()) {
            break;
        }
        if attempts == 40 {
            tracing::error!(
                "Repurposed Structures: Failed to create valid structure with all required pieces starting from this pool file: {}",
                structure.start_pool
            );
            break;
        }
        let piece = if attempts > 0 {
            let element = pool.get_random_element(&mut random);
            let bounding_box = element.get_bounding_box(start_piece.pos, rotation);
            new_piece(&element, start_piece.pos, element.get_ground_level_delta(), rotation, bounding_box, liquid)
        } else {
            new_piece(&start_piece.element, start_piece.pos, start_piece.ground_level_delta, rotation, start_piece.piece.bounding_box, liquid)
        };
        components.clear();
        components.push(piece);
        if structure.size > 0 {
            let range = structure.max_distance_from_center.unwrap_or(80);
            let mut octree = Boxes::new(Aabb {
                min: [f64::from(center_x - range), f64::from(center_y - 120), f64::from(center_z - range)],
                max: [f64::from(center_x + range + 1), f64::from(center_y + 180 + 1), f64::from(center_z + range + 1)],
            });
            octree.add(Aabb::of(&start_bounds));
            let mut assembler = Assembler {
                max_depth: structure.size,
                random: &mut random,
                current: HashMap::new(),
                maximum: maximum.clone(),
                required: required.unwrap_or_default().to_vec(),
                max_y: if burying.is_none() { max_y } else { i32::MAX },
                min_y: if burying.is_none() { min_y } else { i32::MIN },
                ignore_bounds: structure.pools_that_ignore_boundaries.iter().cloned().collect(),
                liquid,
                octrees: vec![octree],
                pieces: std::mem::take(&mut components),
            };
            for (name, _, _) in &assembler.required {
                assembler.current.entry(name.clone()).or_insert(0);
            }
            for name in assembler.maximum.keys() {
                assembler.current.entry(name.clone()).or_insert(0);
            }
            let mut queue = std::collections::VecDeque::from([(0_usize, 0_usize, center_y + 80, 0)]);
            while let Some((index, octree, top, depth)) = queue.pop_front() {
                assembler.generate(context, index, octree, top, depth, structure.use_bounding_box_hack, &mut queue);
            }
            components = assembler.pieces;
        }
        attempts += 1;
        if run_once {
            break;
        }
    }
    let mut pieces = components;
    if definition.kind == Kind::MineshaftEnd {
        // Its adjuster: the whole moved down under the island's top.
        let top = pieces.iter().map(|piece| piece.piece.bounding_box.max.y).max().unwrap_or(start.0.y);
        if top > max_y {
            for piece in &mut pieces {
                move_properly(piece, 0, max_y - top, 0);
            }
        }
    } else {
        post_layout(definition, context, offset_y, start, &mut pieces);
    }
    let top = pieces.iter().map(|piece| piece.piece.bounding_box.max.y).max()?;
    let mut collector = StructurePiecesCollector::new();
    if top <= context.level_max_y {
        for piece in pieces {
            collector.add_piece(Box::new(piece));
        }
    }
    Some(StructurePosition {
        start_pos: BlockPos::new(center_x, center_y, center_z),
        collector: Arc::new(Mutex::new(collector)),
    })
}

/// `doesNotHaveAllRequiredPieces`.
fn missing(components: &[PoolElementStructurePiece], required: &[(String, i32, i32)]) -> bool {
    required.iter().any(|(name, always, _)| {
        let placed = components
            .iter()
            .filter(|piece| template_of(&piece.element) == Some(name.as_str()))
            .count() as i32;
        always - placed > 0
    })
}

/// `postLayoutAdjustments` of both structures.
fn post_layout(
    definition: &Definition,
    context: &mut StructureGeneratorContext<'_>,
    offset_y: i32,
    target: BlockPos,
    pieces: &mut [PoolElementStructurePiece],
) {
    if definition.mineshaft {
        mineshaft_layout(&definition.structure, context, pieces);
        return;
    }
    let Some(first) = pieces.first() else {
        return;
    };
    // `centerAllPieces` moves boxes and positions, not junctions.
    let (cx, _, cz) = center(&first.piece.bounding_box);
    let (dx, dz) = (target.0.x - cx, target.0.z - cz);
    for piece in pieces.iter_mut() {
        move_piece(piece, dx, 0, dz);
    }
    let structure = &definition.structure;
    if definition.nether {
        nether_layout(structure, context, offset_y, pieces);
        return;
    }
    let Some(burying) = structure.burying_type else {
        return;
    };
    let map = heightmap(structure.project_start_to_heightmap).unwrap_or(Heightmap::WorldSurfaceWg);
    let bounds = pieces[0].piece.bounding_box;
    let sea_level = context.sea_level;
    let allowance = structure.y_allowance;
    let liquid_ok = structure.cannot_spawn_in_liquid || !is_ocean_floor(map);
    match burying {
        BuryingType::LowestCorner => {
            let mut highest = free_height(context, bounds.min.x, bounds.min.z, map) - 1;
            for (x, z) in [(bounds.min.x, bounds.max.z), (bounds.max.x, bounds.min.z), (bounds.max.x, bounds.max.z)] {
                highest = highest.min(free_height(context, x, z, map) - 1);
            }
            let highest = if liquid_ok {
                highest.max(sea_level)
            } else {
                highest.min(sea_level - (bounds.max.y - bounds.min.y + 1))
            };
            offset_to_height(structure, offset_y, pieces, &bounds, highest);
        }
        BuryingType::AverageLand => {
            let (cx, _, cz) = center(&bounds);
            let (lx, lz) = (bounds.max.x - bounds.min.x, bounds.max.z - bounds.min.z);
            #[allow(clippy::cast_possible_truncation)]
            let radius = (f64::from(lx * lx + lz * lz).sqrt() as i32) / 2;
            let mut heights = Vec::new();
            // `xOffset += radius / 2`: a radius under 2 never advances, which vanilla would loop
            // on forever; such a small start piece never gets here.
            let step = (radius / 2).max(1);
            let mut x = -radius;
            while x <= radius {
                let mut z = -radius;
                while z <= radius {
                    heights.push(free_height(context, cx + x, cz + z, map) - 1);
                    z += step;
                }
                x += step;
            }
            let (min_allowed, max_allowed) = (
                allowance.and_then(|allowance| allowance.min_y_allowed).unwrap_or(i32::MIN),
                allowance.and_then(|allowance| allowance.max_y_allowed).unwrap_or(i32::MAX),
            );
            let kept: Vec<i32> = heights.into_iter().filter(|height| *height > min_allowed && *height < max_allowed).collect();
            let mut average = (!kept.is_empty()).then(|| f64::from(kept.iter().sum::<i32>()) / kept.len() as f64);
            if let Some(allowance) = allowance {
                if average.is_none()
                    && let Some(max) = allowance.max_y_allowed
                {
                    average = Some(f64::from(max));
                }
                if average.is_none()
                    && let Some(min) = allowance.min_y_allowed
                {
                    average = Some(f64::from(min));
                }
            }
            let Some(mut average) = average else {
                return;
            };
            if structure.cannot_spawn_in_liquid && !is_ocean_floor(map) {
                average = average.max(f64::from(sea_level));
                if let Some(max) = allowance.and_then(|allowance| allowance.max_y_allowed) {
                    average = average.max(f64::from(max));
                }
            }
            #[allow(clippy::cast_possible_truncation)]
            let amount = average as i32 - pieces[0].piece.bounding_box.min.y + offset_y;
            for piece in pieces.iter_mut() {
                move_properly(piece, 0, amount, 0);
            }
        }
        BuryingType::LowestSide => {
            let (cx, _, cz) = center(&bounds);
            let min_allowed = allowance.and_then(|allowance| allowance.min_y_allowed);
            let mut highest = i32::MAX;
            for (x, z) in [(bounds.min.x, cz), (cx, bounds.max.z), (cx, bounds.min.z), (bounds.max.x, cz)] {
                let land = free_height(context, x, z, map) - 1;
                match min_allowed {
                    Some(min) => {
                        if land >= min {
                            highest = land;
                        }
                    }
                    None => highest = highest.min(land),
                }
            }
            if let Some(min) = min_allowed
                && highest == i32::MAX
            {
                highest = min;
            }
            let highest = if liquid_ok {
                highest.max(sea_level)
            } else {
                highest.min(sea_level - (bounds.max.y - bounds.min.y + 1))
            };
            offset_to_height(structure, offset_y, pieces, &bounds, highest);
        }
    }
}

/// `MineshaftStructure.postLayoutAdjustments`: the pieces moved down so the top one ends 15
/// below the lowest terrain around the chunk, within the allowed range.
fn mineshaft_layout(structure: &RepurposedJigsaw, context: &mut StructureGeneratorContext<'_>, pieces: &mut [PoolElementStructurePiece]) {
    let (x, z) = ((context.chunk_x << 4) + 7, (context.chunk_z << 4) + 7);
    let mut height = free_height(context, x, z, Heightmap::OceanFloorWg) - 1;
    for (dx, dz) in [(0, -16), (16, 0), (0, 16), (-16, 0)] {
        // `height = Math.min(height, …) - 1`: one less for each side.
        height = height.min(free_height(context, x + dx, z + dz, Heightmap::OceanFloorWg)) - 1;
    }
    let allowance = structure.y_allowance;
    let top = allowance.and_then(|allowance| allowance.max_y_allowed).unwrap_or(i32::MAX);
    let bottom = allowance.and_then(|allowance| allowance.min_y_allowed).unwrap_or(i32::MIN);
    let below = (height - 15).max(bottom);
    let Some(top_piece) = pieces.iter().map(|piece| piece.piece.bounding_box.max.y).max() else {
        return;
    };
    if below < top && below < top_piece {
        for piece in pieces.iter_mut() {
            move_properly(piece, 0, below - top_piece, 0);
        }
    }
}

/// `offsetToNewHeight`.
fn offset_to_height(
    structure: &RepurposedJigsaw,
    offset_y: i32,
    pieces: &mut [PoolElementStructurePiece],
    bounds: &BlockBox,
    mut highest: i32,
) {
    if let Some(allowance) = structure.y_allowance {
        // Repurposed Structures compares with `minYAllowed` under a `maxYAllowed` check; without a
        // minimum its `Optional.get` throws, which no pinned structure reaches.
        if let (Some(max), Some(min)) = (allowance.max_y_allowed, allowance.min_y_allowed)
            && bounds.max.y + offset_y < min
        {
            highest = highest.max(max);
        }
        if let Some(min) = allowance.min_y_allowed
            && bounds.min.y + offset_y < min
        {
            highest = highest.min(min);
        }
    }
    let difference = highest - bounds.min.y;
    for piece in pieces.iter_mut() {
        move_properly(piece, 0, difference + offset_y, 0);
    }
}

/// `GenericNetherJigsawStructure.postLayoutAdjustments` after the centering.
fn nether_layout(
    structure: &RepurposedJigsaw,
    context: &mut StructureGeneratorContext<'_>,
    offset_y: i32,
    pieces: &mut [PoolElementStructurePiece],
) {
    let mut whole = pieces[0].piece.bounding_box;
    for piece in pieces.iter() {
        whole.encompass(&piece.piece.bounding_box);
    }
    let (x, _, z) = center(&whole);
    let on_liquid = !structure.cannot_spawn_in_liquid;
    let sea_level = context.sea_level;
    let limit = max_terrain(context);
    let y = match structure.land_search_direction {
        Some(LandSearch::HighestLand) => {
            let mut y = limit - 40;
            loop {
                if y <= sea_level {
                    break y;
                }
                let state = column_block(context, x, z, y);
                if state.can_occlude()
                    && column_block(context, x, z, y + 3).is_air()
                    && (if on_liquid { !state.is_air() } else { state.can_occlude() })
                {
                    break y;
                }
                y -= 1;
            }
        }
        _ => {
            let mut y = sea_level + 1;
            loop {
                if y > limit - 40 {
                    break sea_level;
                }
                let state = column_block(context, x, z, y);
                if (if on_liquid { !state.is_air() } else { state.can_occlude() })
                    && column_block(context, x, z, y + 1).is_air()
                    && column_block(context, x, z, y + 5).is_air()
                {
                    break y + 1;
                }
                y += 1;
            }
        }
    };
    let ledge = structure.ledge_offset_y.unwrap_or(0);
    let base = if y < limit && y > sea_level + 1 { y } else { sea_level };
    let difference = base + ledge - pieces[0].piece.bounding_box.min.y;
    for piece in pieces.iter_mut() {
        move_properly(piece, 0, difference, 0);
    }
    if offset_y != 0 {
        for piece in pieces.iter_mut() {
            move_properly(piece, 0, offset_y, 0);
        }
    }
}

/// An `AABB`: exclusive maxima.
#[derive(Clone, Copy, PartialEq)]
struct Aabb {
    min: [f64; 3],
    max: [f64; 3],
}

impl Aabb {
    /// `AABB.of(BoundingBox)`.
    fn of(bounds: &BlockBox) -> Self {
        Self {
            min: [f64::from(bounds.min.x), f64::from(bounds.min.y), f64::from(bounds.min.z)],
            max: [f64::from(bounds.max.x + 1), f64::from(bounds.max.y + 1), f64::from(bounds.max.z + 1)],
        }
    }

    fn deflate(self, amount: f64) -> Self {
        Self {
            min: self.min.map(|value| value + amount),
            max: self.max.map(|value| value - amount),
        }
    }

    fn contains(&self, point: [f64; 3]) -> bool {
        (0..3).all(|axis| point[axis] >= self.min[axis] && point[axis] < self.max[axis])
    }

    fn intersects(&self, other: &Self) -> bool {
        (0..3).all(|axis| self.min[axis] < other.max[axis] && self.max[axis] > other.min[axis])
    }
}

/// `BoxOctree`: its octants only speed up the queries, which a list of its boxes answers alike.
struct Boxes {
    boundary: Aabb,
    boxes: Vec<Aabb>,
}

impl Boxes {
    fn new(boundary: Aabb) -> Self {
        Self { boundary, boxes: Vec::new() }
    }

    fn add(&mut self, aabb: Aabb) {
        if !self.boxes.contains(&aabb) {
            self.boxes.push(aabb);
        }
    }

    fn boundary_contains(&self, pos: BlockPos) -> bool {
        self.boundary.contains([f64::from(pos.0.x), f64::from(pos.0.y), f64::from(pos.0.z)])
    }

    fn within_any_box(&self, pos: BlockPos) -> bool {
        let point = [f64::from(pos.0.x), f64::from(pos.0.y), f64::from(pos.0.z)];
        self.boxes.iter().any(|aabb| aabb.contains(point))
    }

    /// `withinBoundsButNotIntersectingChildren`.
    fn fits(&self, aabb: &Aabb) -> bool {
        self.boundary.contains(aabb.min)
            && self.boundary.contains(aabb.max)
            && !self.boxes.iter().any(|other| other.intersects(aabb))
    }
}

/// `PieceLimitedJigsawManager.Assembler`: the pieces, by index, and their octrees, by index.
struct Assembler<'r> {
    max_depth: i32,
    random: &'r mut RandomGenerator,
    current: HashMap<String, i32>,
    maximum: HashMap<String, i32>,
    required: Vec<(String, i32, i32)>,
    max_y: i32,
    min_y: i32,
    ignore_bounds: HashSet<String>,
    liquid: LiquidSettings,
    octrees: Vec<Boxes>,
    pieces: Vec<PoolElementStructurePiece>,
}

/// `JigsawBlock.canAttach`.
pub(super) fn can_attach(source: &JigsawBlock, target: &JigsawBlock) -> bool {
    source.facing == target.facing.opposite()
        && (source.joint == JigsawJointType::Rollable || source.up == target.up)
        && source.target == target.name
}

pub(super) fn shuffled_rotations(random: &mut RandomGenerator) -> [Rotation; 4] {
    let mut rotations = Rotation::values();
    for i in (1..4).rev() {
        let j = random.next_bounded_i32(i as i32 + 1) as usize;
        rotations.swap(i, j);
    }
    rotations
}

pub(super) fn step_y(direction: pumpkin_util::BlockDirection) -> i32 {
    match direction {
        pumpkin_util::BlockDirection::Up => 1,
        pumpkin_util::BlockDirection::Down => -1,
        _ => 0,
    }
}

impl Assembler<'_> {
    /// `generatePiece` for the piece at `index`, with the octree at `octree`.
    #[allow(clippy::too_many_arguments)]
    fn generate(
        &mut self,
        context: &mut StructureGeneratorContext<'_>,
        index: usize,
        octree: usize,
        top: i32,
        depth: i32,
        hack: bool,
        queue: &mut std::collections::VecDeque<(usize, usize, i32, i32)>,
    ) {
        let element = Arc::clone(&self.pieces[index].element);
        let (pos, rotation, bounds) = (self.pieces[index].pos, self.pieces[index].rotation, self.pieces[index].piece.bounding_box);
        let piece_min_y = bounds.min.y;
        let mut inner: Option<usize> = None;
        for jigsaw in element.get_shuffled_jigsaw_blocks(pos, rotation, self.random) {
            let direction = jigsaw.facing;
            let target = jigsaw.pos.offset(direction.to_vector());
            let Some(pool) = TemplatePool::discover(&jigsaw.pool) else {
                tracing::warn!("Repurposed Structures: Empty or nonexistent pool: {}", jigsaw.pool);
                continue;
            };
            if pool.elements().is_empty() && jigsaw.pool != "minecraft:empty" {
                tracing::warn!("Repurposed Structures: Empty or nonexistent pool: {}", jigsaw.pool);
                continue;
            }
            let inside = bounds.contains_pos(&target.0);
            let (octree_to_use, bounds_top) = if inside {
                let created = *inner.get_or_insert_with(|| {
                    self.octrees.push(Boxes::new(Aabb::of(&bounds)));
                    self.octrees.len() - 1
                });
                (created, piece_min_y)
            } else {
                (octree, top)
            };
            if depth != self.max_depth {
                let candidates: Vec<Arc<PoolElement>> = pool.elements().to_vec();
                if self.process(context, candidates, hack, &jigsaw, target, piece_min_y, index, octree_to_use, depth, bounds_top, false, queue) {
                    continue;
                }
            }
            let Some(fallback) = TemplatePool::discover(&pool.fallback) else {
                continue;
            };
            let ignore = self.ignore_bounds.contains(&fallback.id);
            self.process(context, fallback.elements().to_vec(), hack, &jigsaw, target, piece_min_y, index, octree_to_use, depth, bounds_top, ignore, queue);
        }
    }

    /// `processList`: whether a piece attached.
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    fn process(
        &mut self,
        context: &mut StructureGeneratorContext<'_>,
        mut candidates: Vec<Arc<PoolElement>>,
        hack: bool,
        jigsaw: &JigsawBlock,
        target: BlockPos,
        piece_min_y: i32,
        parent: usize,
        octree: usize,
        depth: i32,
        bounds_top: i32,
        ignore_bounds: bool,
        queue: &mut std::collections::VecDeque<(usize, usize, i32, i32)>,
    ) -> bool {
        let parent_element = Arc::clone(&self.pieces[parent].element);
        let parent_rigid = parent_element.projection == JigsawProjection::Rigid;
        let parent_ocean = ocean_bottom(&parent_element);
        let jigsaw_relative_y = jigsaw.pos.0.y - piece_min_y;
        let mut surface: Option<i32> = None;
        let mut total: i32 = candidates.iter().map(|element| element.weight as i32).sum();
        while !candidates.is_empty() {
            let mut chosen: Option<usize> = None;
            let needed = self.required.iter().find(|(name, always, _)| self.current.get(name).copied().unwrap_or(0) < *always).cloned();
            if let Some((name, _, distance)) = needed {
                for (i, candidate) in candidates.iter().enumerate() {
                    if template_of(candidate) == Some(name.as_str()) {
                        if depth >= (self.max_depth - 1).min(distance) {
                            chosen = Some(i);
                        } else {
                            total -= candidate.weight as i32;
                            candidates.remove(i);
                        }
                        break;
                    }
                }
            }
            let chosen = match chosen {
                Some(chosen) => chosen,
                None => {
                    if total <= 0 {
                        return false;
                    }
                    let mut weight = self.random.next_bounded_i32(total) + 1;
                    let mut found = candidates.len() - 1;
                    for (i, candidate) in candidates.iter().enumerate() {
                        weight -= candidate.weight as i32;
                        if weight <= 0 {
                            found = i;
                            break;
                        }
                    }
                    found
                }
            };
            let candidate = Arc::clone(&candidates[chosen]);
            if candidate.is_empty() {
                return false;
            }
            let name = template_of(&candidate).map(str::to_owned);
            if let Some(name) = &name
                && let (Some(current), Some(maximum)) = (self.current.get(name), self.maximum.get(name))
                && current >= maximum
            {
                total -= candidate.weight as i32;
                candidates.remove(chosen);
                continue;
            }
            let candidate_rigid = candidate.projection == JigsawProjection::Rigid;
            let candidate_ocean = ocean_bottom(&candidate);
            if ignore_bounds
                || !candidate_rigid
                || (self.octrees[octree].boundary_contains(target) && !self.octrees[octree].within_any_box(target))
            {
                for rotation in shuffled_rotations(self.random) {
                    let candidate_jigsaws = candidate.get_shuffled_jigsaw_blocks(BlockPos::ZERO, rotation, self.random);
                    let temp = candidate.get_bounding_box(BlockPos::ZERO, rotation);
                    let adjustments = if hack && temp.max.y - temp.min.y + 1 <= 16 {
                        candidate_jigsaws
                            .iter()
                            .map(|block| {
                                if !temp.contains_pos(&block.pos.offset(block.facing.to_vector()).0) {
                                    return 0;
                                }
                                let Some(pool) = TemplatePool::discover(&block.pool) else {
                                    return 0;
                                };
                                let fallback = TemplatePool::discover(&pool.fallback).map_or(0, |fallback| fallback.get_max_size());
                                pool.get_max_size().max(fallback)
                            })
                            .max()
                            .unwrap_or(0)
                    } else {
                        0
                    };
                    for candidate_jigsaw in &candidate_jigsaws {
                        if !can_attach(jigsaw, candidate_jigsaw) {
                            continue;
                        }
                        let candidate_pos = candidate_jigsaw.pos;
                        let relative = BlockPos::new(
                            target.0.x - candidate_pos.0.x,
                            target.0.y - candidate_pos.0.y,
                            target.0.z - candidate_pos.0.z,
                        );
                        let candidate_box = candidate.get_bounding_box(relative, rotation);
                        let candidate_relative_y = candidate_pos.0.y;
                        let offset_needed = jigsaw_relative_y - candidate_relative_y + step_y(jigsaw.facing);
                        let mut surface_height = |context: &mut StructureGeneratorContext<'_>| {
                            *surface.get_or_insert_with(|| {
                                let map = if !candidate_ocean && !parent_ocean { Heightmap::WorldSurfaceWg } else { Heightmap::OceanFloorWg };
                                free_height(context, jigsaw.pos.0.x, jigsaw.pos.0.z, map)
                            })
                        };
                        let adjusted_min_y = if parent_rigid && !parent_ocean && candidate_rigid && !candidate_ocean {
                            piece_min_y + offset_needed
                        } else {
                            surface_height(context) - candidate_relative_y
                        };
                        let piece_offset = adjusted_min_y - candidate_box.min.y;
                        let mut adjusted_box = candidate_box;
                        adjusted_box.move_pos(0, piece_offset, 0);
                        let adjusted_pos = relative.add(0, piece_offset, 0);
                        if adjustments > 0 {
                            let k2 = (adjustments + 1).max(adjusted_box.max.y - adjusted_box.min.y);
                            adjusted_box.max.y = adjusted_box.max.y.max(adjusted_box.min.y + k2);
                        }
                        if adjusted_box.max.y > self.max_y || adjusted_box.min.y < self.min_y {
                            continue;
                        }
                        let aabb = Aabb::of(&adjusted_box);
                        if !(ignore_bounds || self.octrees[octree].fits(&aabb.deflate(0.25))) {
                            continue;
                        }
                        self.octrees[octree].add(aabb);
                        let parent_delta = self.pieces[parent].ground_level_delta;
                        let ground_delta = if candidate_rigid && !candidate_ocean {
                            parent_delta - offset_needed
                        } else {
                            candidate.get_ground_level_delta()
                        };
                        let mut piece = new_piece(&candidate, adjusted_pos, ground_delta, rotation, adjusted_box, self.liquid);
                        let jigsaw_y = if parent_rigid && !parent_ocean {
                            piece_min_y + jigsaw_relative_y
                        } else if candidate_rigid && !candidate_ocean {
                            adjusted_min_y + candidate_relative_y
                        } else {
                            surface_height(context) + offset_needed / 2
                        };
                        self.pieces[parent].junctions.push(JigsawJunction {
                            source_x: target.0.x,
                            source_ground_y: jigsaw_y - jigsaw_relative_y + parent_delta,
                            source_z: target.0.z,
                            delta_y: offset_needed,
                            projection: candidate.projection,
                        });
                        piece.junctions.push(JigsawJunction {
                            source_x: jigsaw.pos.0.x,
                            source_ground_y: jigsaw_y - candidate_relative_y + ground_delta,
                            source_z: jigsaw.pos.0.z,
                            delta_y: -offset_needed,
                            projection: parent_element.projection,
                        });
                        self.pieces.push(piece);
                        if depth < self.max_depth {
                            queue.push_back((self.pieces.len() - 1, octree, bounds_top, depth + 1));
                        }
                        if let Some(name) = &name
                            && let Some(count) = self.current.get_mut(name)
                        {
                            *count += 1;
                        }
                        return true;
                    }
                }
            }
            total -= candidate.weight as i32;
            candidates.remove(chosen);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_hash_as_java() {
        assert_eq!(java_hash(""), 0);
        assert_eq!(java_hash("minecraft"), 695_073_197);
    }

    /// The orders a JDK 25 `new HashMap<>(map)` of `Identifier`-hashed keys gives.
    #[test]
    fn required_pieces_iterate_as_a_java_hash_map() {
        let names = |list: &[&str]| list.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
        let jungle = names(&[
            "repurposed_structures:fortresses/jungle/spawner",
            "repurposed_structures:fortresses/jungle/balcony",
            "repurposed_structures:fortresses/jungle/turn_inside_chest",
        ]);
        assert_eq!(java_hash_map_order(jungle.clone()), jungle);
        let many: Vec<String> = (1..=14).map(|i| format!("a:p{i}")).collect();
        let expected = [1, 2, 3, 4, 5, 6, 7, 8, 9, 11, 10, 13, 12, 14].map(|i| format!("a:p{i}"));
        assert_eq!(java_hash_map_order(many), expected);
    }

    #[test]
    fn boxes_answer_as_the_octree() {
        let mut boxes = Boxes::new(Aabb { min: [0.0; 3], max: [10.0; 3] });
        boxes.add(Aabb { min: [0.0; 3], max: [2.0; 3] });
        assert!(boxes.within_any_box(BlockPos::new(1, 1, 1)));
        assert!(!boxes.within_any_box(BlockPos::new(2, 1, 1)));
        assert!(boxes.fits(&Aabb { min: [2.0, 0.0, 0.0], max: [4.0, 2.0, 2.0] }.deflate(0.25)));
        assert!(!boxes.fits(&Aabb { min: [1.0, 0.0, 0.0], max: [4.0, 2.0, 2.0] }.deflate(0.25)));
    }
}

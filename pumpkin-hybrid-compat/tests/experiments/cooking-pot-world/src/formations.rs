//! Formations 1.0.4's structure types, which the host runs natively for the pinned library:
//! `SimpleStructure` and `PiecedStructure.findGenerationPoint` with their `StructurePlacement`.
//! Both take a random element of the pool, a random column of the start chunk and a random
//! rotation, then ask the placement for a height over the element's box.

use pumpkin_data::{Block, BlockState, Mirror, Rotation};
use pumpkin_hybrid_compat::worldgen::jigsaw_structure::FormationsPlacement as Placement;
use pumpkin_util::{
    math::{block_box::BlockBox, position::BlockPos},
    random::RandomImpl,
};
use pumpkin_world::generation::structure::{
    CustomGenerator,
    piece::StructurePieceType,
    structures::{
        HeightSampler, StructureGeneratorContext, StructurePiece, StructurePiecesCollector,
        StructurePosition,
        jigsaw::{PoolElementStructurePiece, TemplatePool},
        jigsaw_placement::{FreeSpace, LiquidSettings, place_children},
    },
};
use std::sync::{Arc, Mutex};

pub(super) enum Kind {
    Simple,
    /// `max_depth` and `max_distance_from_center`.
    Pieced(i32, i32),
}

pub(super) struct Start {
    pub(super) pool: String,
    pub(super) placement: Placement,
    pub(super) kind: Kind,
}

pub(super) fn generator(start: Start) -> CustomGenerator {
    Box::new(move |mut context, _| find(&start, &mut context))
}

fn find(start: &Start, context: &mut StructureGeneratorContext<'_>) -> Option<StructurePosition> {
    let pool = TemplatePool::discover(&start.pool)?;
    let element = pool.get_random_element(&mut context.random);
    if element.is_empty() {
        return None;
    }
    let x = context.chunk_x * 16 + context.random.next_bounded_i32(16);
    let z = context.chunk_z * 16 + context.random.next_bounded_i32(16);
    let rotation = Rotation::from_index(context.random.next_bounded_i32(4) as u8);
    let bounds = element.get_bounding_box(BlockPos::new(x, 0, z), rotation);
    let height = find_height(start.placement, context, &bounds)?;
    let delta = element.get_ground_level_delta();
    let piece = |pos: BlockPos, bounding_box: BlockBox| {
        Box::new(PoolElementStructurePiece {
            piece: StructurePiece::new(StructurePieceType::Jigsaw, bounding_box, 0),
            projection: element.projection,
            element: Arc::clone(&element),
            pos,
            rotation,
            mirror: Mirror::None,
            jigsaw_blocks: Vec::new(),
            junctions: Vec::new(),
            ground_level_delta: delta,
            liquid_settings: LiquidSettings::ApplyWaterlog,
        })
    };
    match start.kind {
        Kind::Simple => {
            let y = height - delta + 1;
            if y < level_min_y(context) {
                return None;
            }
            let pos = BlockPos::new(x, y, z);
            let mut bounding_box = bounds;
            bounding_box.move_pos(0, y, 0);
            let mut collector = StructurePiecesCollector::new();
            collector.add_piece(piece(pos, bounding_box));
            Some(StructurePosition {
                start_pos: pos,
                collector: Arc::new(Mutex::new(collector)),
            })
        }
        Kind::Pieced(max_depth, max_distance) => {
            let pos = BlockPos::new(x, height + 1, z);
            let unmoved = element.get_bounding_box(pos, rotation);
            let mut start_piece = piece(pos, unmoved);
            let centered = BlockPos::new(
                (unmoved.max.x + unmoved.min.x) / 2,
                pos.0.y,
                (unmoved.max.z + unmoved.min.z) / 2,
            );
            let offset = pos.0.y - (unmoved.min.y + delta);
            start_piece.piece.bounding_box.move_pos(0, offset, 0);
            start_piece.pos = start_piece.pos.add(0, offset, 0);
            // `AABB(centeredPos).inflate(d)` holds blocks from `c - d` to `c + d`.
            let space = BlockBox::new(
                centered.0.x - max_distance,
                centered.0.y - max_distance,
                centered.0.z - max_distance,
                centered.0.x + max_distance,
                centered.0.y + max_distance,
                centered.0.z + max_distance,
            );
            // `BoundingBox.move` moves the piece's own box, which the allowed space then leaves out.
            let moved = start_piece.piece.bounding_box;
            let collector = place_children(
                context,
                start_piece,
                max_depth,
                FreeSpace::new(space, moved),
                LiquidSettings::ApplyWaterlog,
            );
            Some(StructurePosition {
                start_pos: centered,
                collector: Arc::new(Mutex::new(collector)),
            })
        }
    }
}

fn level_min_y(context: &StructureGeneratorContext<'_>) -> i32 {
    context
        .height_sampler
        .as_deref()
        .and_then(HeightSampler::world_height_limits)
        .map_or(context.min_y, |(min, _)| min)
}

/// `StructurePlacement.findHeight`.
fn find_height(
    placement: Placement,
    context: &mut StructureGeneratorContext<'_>,
    bounds: &BlockBox,
) -> Option<i32> {
    let is = |block: &'static Block| {
        move |state: &BlockState| Block::from_state_id(state.id).id == block.id
    };
    match placement {
        Placement::Surface => find_from_top(context, bounds, 10, 3.0, &BlockState::is_solid),
        Placement::OnWater => find_from_top(context, bounds, 1, 1.0, &is(&Block::WATER)),
        Placement::OnLava => find_from_top(context, bounds, 1, 1.0, &is(&Block::LAVA)),
        Placement::Ceiling => ceiling(context, bounds),
        Placement::Underground => {
            let Space { min, max, span, .. } = underground_space(context, bounds)?;
            Some(min + 1 + context.random.next_bounded_i32(max - min - span - 2))
        }
        Placement::UndergroundSurface => {
            underground_floor(context, bounds, Step::Down, 20, &BlockState::is_solid)
        }
        Placement::UndergroundCeiling => {
            underground_floor(context, bounds, Step::Up, 30, &BlockState::is_solid)
        }
        Placement::UndergroundOnLava => {
            underground_floor(context, bounds, Step::Down, 40, &is(&Block::LAVA))
        }
        Placement::UndergroundBuried => buried(context, bounds),
    }
}

/// `NoiseColumn.getBlock`: air outside the noise column.
fn block_at(sampler: &mut dyn HeightSampler, x: i32, z: i32, y: i32) -> &'static BlockState {
    sampler
        .sample_column_block(x, z, y)
        .unwrap_or(Block::AIR.default_state)
}

/// `Math.round(IntStream.average())`.
fn rounded_mean(values: &[i32]) -> i32 {
    let mean = f64::from(values.iter().sum::<i32>()) / values.len() as f64;
    (mean + 0.5).floor() as i32
}

/// The highest occupied block of each column, capped at the top of the level.
fn highest(context: &mut StructureGeneratorContext<'_>, x: i32, z: i32) -> Option<i32> {
    let max_y = context.level_max_y;
    let sampler = context.height_sampler.as_deref_mut()?;
    Some((sampler.estimate_height(x, z) - 1).min(max_y))
}

/// `CEILING`: each column's lowest non-air block above the bottom.
fn ceiling(context: &mut StructureGeneratorContext<'_>, bounds: &BlockBox) -> Option<i32> {
    let min_y = level_min_y(context);
    let mut heights = [0; 5];
    for (height, (x, z)) in heights.iter_mut().zip(corners_and_center(bounds)) {
        let top = highest(context, x, z)?;
        let sampler = context.height_sampler.as_deref_mut()?;
        *height = (min_y + 1..top).find(|&y| !block_at(sampler, x, z, y).is_air())?;
    }
    let average = rounded_mean(&heights);
    let offsets = heights.map(|y| (average - y).abs());
    (f64::from(offsets.iter().sum::<i32>()) / 5.0 <= 4.0).then_some(average)
}

/// The gap the underground placements search: the highest of the columns' lowest non-air
/// blocks (`min`), the lowest of their highest blocks (`max`) and the box's height.
struct Space {
    columns: [(i32, i32); 5],
    min: i32,
    max: i32,
    span: i32,
}

/// The shared head of the underground placements, or `None` when the gap cannot hold the box.
fn underground_space(
    context: &mut StructureGeneratorContext<'_>,
    bounds: &BlockBox,
) -> Option<Space> {
    let min_y = level_min_y(context);
    let columns = corners_and_center(bounds);
    let (mut min, mut max) = (i32::MIN, i32::MAX);
    for &(x, z) in &columns {
        let top = highest(context, x, z)?;
        let sampler = context.height_sampler.as_deref_mut()?;
        let lowest = (min_y + 1..top).find(|&y| !block_at(sampler, x, z, y).is_air())?;
        min = min.max(lowest);
        max = max.min(top);
    }
    let span = bounds.max.y - bounds.min.y + 1;
    (max - min - 2 > span).then_some(Space {
        columns,
        min,
        max,
        span,
    })
}

#[derive(Clone, Copy)]
enum Step {
    Down,
    Up,
}

/// `UNDERGROUND_SURFACE`, `UNDERGROUND_CEILING` and `UNDERGROUND_ON_LAVA`: from a random
/// height, leave the solid ground, cross the air in `step`'s direction and land on a block
/// that passes `target`.
fn underground_floor(
    context: &mut StructureGeneratorContext<'_>,
    bounds: &BlockBox,
    step: Step,
    max_air: i32,
    target: &dyn Fn(&BlockState) -> bool,
) -> Option<i32> {
    let Space {
        columns,
        min,
        max,
        span,
    } = underground_space(context, bounds)?;
    let height = min + 1 + context.random.next_bounded_i32(max - min - span - 2);
    let delta = match step {
        Step::Down => -1,
        Step::Up => 1,
    };
    let sampler = context.height_sampler.as_deref_mut()?;
    let mut heights = [0; 5];
    for (slot, &(x, z)) in heights.iter_mut().zip(&columns) {
        let mut y = height;
        let mut i = 0;
        while i < 10 && y > min && !block_at(sampler, x, z, y).is_air() {
            y += delta;
            i += 1;
        }
        if !block_at(sampler, x, z, y).is_air() {
            return None;
        }
        y += delta;
        let mut i = 0;
        while i < max_air && block_at(sampler, x, z, y).is_air() {
            y += delta;
            i += 1;
        }
        if !target(block_at(sampler, x, z, y)) {
            return None;
        }
        *slot = y;
    }
    let average = rounded_mean(&heights);
    let offsets = heights.map(|y| (average - y).abs());
    let worst = offsets.into_iter().max().unwrap_or(0);
    (worst <= 5 && f64::from(offsets.iter().sum::<i32>()) / 5.0 <= 3.0).then_some(average)
}

/// `UNDERGROUND_BURIED`: a height whose columns are solid over the whole box and two more.
fn buried(context: &mut StructureGeneratorContext<'_>, bounds: &BlockBox) -> Option<i32> {
    let Space {
        columns,
        min,
        max,
        span,
    } = underground_space(context, bounds)?;
    let height = min + span + 1 + context.random.next_bounded_i32(max - min - span - 2);
    let sampler = context.height_sampler.as_deref_mut()?;
    let mut solid = |x, z, y| block_at(sampler, x, z, y).is_solid();
    let mut heights = [0; 5];
    for (slot, &(x, z)) in heights.iter_mut().zip(&columns) {
        let mut y = height;
        let mut i = 0;
        while i < 10 && y > min && !solid(x, z, y) {
            y -= 1;
            i += 1;
        }
        if !solid(x, z, y) {
            return None;
        }
        y -= 2;
        for _ in 0..span {
            if !solid(x, z, y) {
                return None;
            }
            y -= 1;
        }
        if !(solid(x, z, y) && solid(x, z, y - 1)) {
            return None;
        }
        *slot = y;
    }
    let average = rounded_mean(&heights);
    columns
        .iter()
        .all(|&(x, z)| solid(x, z, average) && solid(x, z, average + span))
        .then_some(average)
}

/// `cornersAndCenter`: the four corners, then `BoundingBox.getCenter`.
fn corners_and_center(bounds: &BlockBox) -> [(i32, i32); 5] {
    let (min, max) = (bounds.min, bounds.max);
    [
        (min.x, min.z),
        (min.x, max.z),
        (max.x, max.z),
        (max.x, min.z),
        (
            min.x + (max.x - min.x + 1) / 2,
            min.z + (max.z - min.z + 1) / 2,
        ),
    ]
}

/// `findFromTop` over `WORLD_SURFACE_WG`: every column's highest block must pass `target`,
/// and the heights may not stray from their rounded mean by more than the offsets.
fn find_from_top(
    context: &mut StructureGeneratorContext<'_>,
    bounds: &BlockBox,
    max_offset: i32,
    max_average_offset: f64,
    target: &dyn Fn(&BlockState) -> bool,
) -> Option<i32> {
    let min_y = level_min_y(context);
    let sampler = context.height_sampler.as_deref_mut()?;
    let mut heights = [0; 5];
    let columns = corners_and_center(bounds);
    for (height, &(x, z)) in heights.iter_mut().zip(&columns) {
        // `getFirstOccupiedHeight`: the first free block above, less one.
        *height = sampler.estimate_height(x, z) - 1;
    }
    if heights.iter().any(|&y| y <= min_y) {
        return None;
    }
    for (&y, &(x, z)) in heights.iter().zip(&columns) {
        if !sampler.sample_column_block(x, z, y).is_some_and(target) {
            return None;
        }
    }
    let mean = f64::from(heights.iter().sum::<i32>()) / 5.0;
    // `Math.round(double)`.
    let average = (mean + 0.5).floor() as i32;
    let offsets = heights.map(|y| (average - y).abs());
    let worst = offsets.into_iter().max().unwrap_or(0);
    let mean_offset = f64::from(offsets.iter().sum::<i32>()) / 5.0;
    (worst <= max_offset && mean_offset <= max_average_offset).then_some(average)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Netherrack with one cave from y 11 to 40.
    struct Cave;

    impl HeightSampler for Cave {
        fn estimate_height(&mut self, _: i32, _: i32) -> i32 {
            128
        }

        fn sample_column_block(&mut self, _: i32, _: i32, y: i32) -> Option<&'static BlockState> {
            Some(match y {
                11..=40 => Block::AIR.default_state,
                0..=127 => Block::NETHERRACK.default_state,
                _ => Block::AIR.default_state,
            })
        }
    }

    #[test]
    fn underground_surface_lands_on_the_cave_floor() {
        use pumpkin_util::random::{RandomGenerator, legacy_rand::LegacyRand};
        let bounds = BlockBox::new(0, 0, 0, 6, 4, 6);
        let mut found = 0;
        for seed in 0..64 {
            let mut cave = Cave;
            let mut context = StructureGeneratorContext {
                seed: 0,
                chunk_x: 0,
                chunk_z: 0,
                random: RandomGenerator::Legacy(LegacyRand::from_seed(seed)),
                sea_level: 32,
                min_y: 0,
                height: 128,
                level_max_y: 255,
                height_sampler: Some(&mut cave),
                structure_key: None,
            };
            let height = find_height(Placement::UndergroundSurface, &mut context, &bounds);
            assert!(height.is_none_or(|y| y == 10), "{height:?}");
            found += usize::from(height.is_some());
        }
        assert!(found > 0);
    }

    #[test]
    fn corners_come_before_the_center_of_the_box() {
        let bounds = BlockBox::new(10, 0, 20, 14, 5, 27);
        assert_eq!(
            corners_and_center(&bounds),
            [(10, 20), (10, 27), (14, 27), (14, 20), (12, 24)]
        );
    }
}

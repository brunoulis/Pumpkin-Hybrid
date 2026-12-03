//! Repurposed Structures 7.8.4's `MonumentStructure`: vanilla's ocean monument room graph,
//! each room and opening a piece of the `monuments/<type>/` pools of the pinned JAR, then the
//! whole turned about the start chunk. Ported from its 7.8.4 `MonumentPieces` (LGPL-3.0).

use std::sync::{Arc, Mutex};

use pumpkin_data::Rotation;
use pumpkin_util::{
    BlockDirection,
    math::position::BlockPos,
    random::{RandomGenerator, RandomImpl},
};
use pumpkin_world::generation::structure::{
    CustomGenerator,
    structures::{
        StructurePiecesCollector, StructurePosition, create_chunk_random,
        jigsaw::{PoolElementStructurePiece, TemplatePool},
        jigsaw_placement::LiquidSettings,
        ocean_monument::graph::RoomGraph,
    },
};

use super::repurposed::{Heightmap, free_height, move_properly, new_piece};

/// A `repurposed_structures:monument_structure`, as registered.
pub(super) struct Monument {
    pub monument_type: String,
    pub biome_radius: Option<i32>,
    pub fixed_y: Option<i32>,
    pub center_weight: Option<f32>,
    pub liquid: LiquidSettings,
}

pub(super) fn generator(monument: Monument) -> CustomGenerator {
    let monument = Arc::new(monument);
    Box::new(move |mut context, valid_biome| {
        let mut random = create_chunk_random(context.seed, context.chunk_x, context.chunk_z);
        let (x, z) = ((context.chunk_x << 4) + 8, (context.chunk_z << 4) + 8);
        let height = match monument.fixed_y {
            Some(y) => y,
            None => {
                let center = free_height(&mut context, x, z, Heightmap::WorldSurfaceWg) - 1;
                let mut highest = center;
                for (dx, dz) in [(29, 29), (-29, 29), (29, -29), (-29, -29)] {
                    highest = highest.min(free_height(&mut context, x + dx, z + dz, Heightmap::WorldSurfaceWg) - 1);
                }
                ((highest - center) as f32 / monument.center_weight.unwrap_or(1.0)) as i32 + center
            }
        };
        if height <= context.min_y {
            return None;
        }
        if let Some(radius) = monument.biome_radius {
            let quart_y = height >> 2;
            for chunk_x in context.chunk_x - radius..=context.chunk_x + radius {
                for chunk_z in context.chunk_z - radius..=context.chunk_z + radius {
                    if !valid_biome(BlockPos::new(chunk_x << 4, quart_y << 2, chunk_z << 4)) {
                        return None;
                    }
                }
            }
        }
        let mut builder = Builder {
            random: &mut random,
            prefix: format!("repurposed_structures:monuments/{}/", monument.monument_type),
            liquid: monument.liquid,
            pieces: Vec::new(),
        };
        let mut pieces = builder.building();
        for piece in &mut pieces {
            move_properly(piece, x, height, z);
        }
        let rotation = Rotation::from_index(random.next_bounded_i32(4) as u8);
        let (main_x, main_z) = turn(-29, -29, rotation);
        let mut collector = StructurePiecesCollector::new();
        for mut piece in pieces {
            piece.rotation = piece.rotation.then(rotation);
            let (offset_x, offset_z) = (piece.pos.0.x - x, piece.pos.0.z - z);
            let (turned_x, turned_z) = turn(offset_x, offset_z, rotation);
            move_properly(&mut piece, turned_x - offset_x, 0, turned_z - offset_z);
            move_properly(&mut piece, main_x, 0, main_z);
            // The template's box with the monument's rotation alone, as Repurposed Structures has it.
            piece.piece.bounding_box = piece.element.get_bounding_box(piece.pos, rotation);
            collector.add_piece(Box::new(piece));
        }
        Some(StructurePosition {
            start_pos: BlockPos::new(x, height, z),
            collector: Arc::new(Mutex::new(collector)),
        })
    })
}

/// `BlockPos.rotate` of a horizontal offset.
const fn turn(x: i32, z: i32, rotation: Rotation) -> (i32, i32) {
    match rotation {
        Rotation::None => (x, z),
        Rotation::Clockwise90 => (-z, x),
        Rotation::Rotate180 => (-x, -z),
        Rotation::CounterClockwise90 => (z, -x),
    }
}

/// `getOpeningRotationFull`.
const fn opening_rotation(direction: BlockDirection) -> Rotation {
    match direction {
        BlockDirection::East => Rotation::Clockwise90,
        BlockDirection::South => Rotation::Rotate180,
        BlockDirection::West => Rotation::CounterClockwise90,
        _ => Rotation::None,
    }
}

const HORIZONTAL: [BlockDirection; 4] = [BlockDirection::North, BlockDirection::East, BlockDirection::South, BlockDirection::West];
const UP: BlockDirection = BlockDirection::Up;
const DOWN: BlockDirection = BlockDirection::Down;
const NORTH: BlockDirection = BlockDirection::North;
const SOUTH: BlockDirection = BlockDirection::South;
const EAST: BlockDirection = BlockDirection::East;
const WEST: BlockDirection = BlockDirection::West;

/// The fitters of `MonumentBuilding`, in the order it tries them.
#[derive(Clone, Copy)]
enum Fitter {
    DoubleXY,
    DoubleYZ,
    DoubleZ,
    DoubleX,
    DoubleY,
    SimpleTop,
    SimplePillar,
    Simple,
}

const FITTERS: [Fitter; 8] = [
    Fitter::DoubleXY,
    Fitter::DoubleYZ,
    Fitter::DoubleZ,
    Fitter::DoubleX,
    Fitter::DoubleY,
    Fitter::SimpleTop,
    Fitter::SimplePillar,
    Fitter::Simple,
];

struct Builder<'r> {
    random: &'r mut RandomGenerator,
    prefix: String,
    liquid: LiquidSettings,
    pieces: Vec<PoolElementStructurePiece>,
}

/// An opening's position adjustment per rotation: clockwise, 180, counterclockwise, none.
type Adjust = [(i32, i32, i32); 4];

fn adjusted(pos: BlockPos, rotation: Rotation, adjust: Adjust) -> BlockPos {
    let (x, y, z) = match rotation {
        Rotation::Clockwise90 => adjust[0],
        Rotation::Rotate180 => adjust[1],
        Rotation::CounterClockwise90 => adjust[2],
        Rotation::None => adjust[3],
    };
    pos.add(x, y, z)
}

fn relative(pos: BlockPos, direction: BlockDirection, distance: i32) -> BlockPos {
    let step = direction.to_vector();
    pos.add(step.x * distance, step.y * distance, step.z * distance)
}

/// The west, north and floor openings of the double X room's halves.
const X_WEST: Adjust = [(0, 0, 0), (1, 0, 0), (1, 0, 1), (0, 0, 1)];
const X_EAST: Adjust = [(0, 0, 0), (1, 0, 0), (0, 0, 0), (0, 0, 1)];
const Z_SOUTH: Adjust = [(-1, 0, -1), (0, 0, -1), (0, 0, 0), (0, 0, 0)];
const Z_NORTH: Adjust = [(0, 0, -1), (1, 0, -1), (1, 0, 0), (0, 0, 0)];
const SIMPLE: Adjust = [(1, 0, 0), (1, 0, 1), (0, 0, 1), (0, 0, 0)];

impl Builder<'_> {
    /// `getJigsawPiece`: a piece of the pool's random element.
    fn piece(&mut self, pool: &str, pos: BlockPos, rotation: Rotation) {
        let id = format!("{}{pool}", self.prefix);
        let pool = TemplatePool::discover(&id).filter(|pool| !pool.elements().is_empty());
        let element = pool.and_then(|pool| {
            let total: i32 = pool.elements().iter().map(|element| element.weight as i32).sum();
            let mut pick = self.random.next_bounded_i32(total.max(1));
            pool.elements()
                .iter()
                .find(|element| {
                    pick -= element.weight as i32;
                    pick < 0
                })
                .cloned()
        });
        let Some(element) = element.filter(|element| !element.is_empty()) else {
            tracing::warn!("Repurposed Structures: Empty or nonexistent pool: {id}  Will not generate monument piece at spot.");
            return;
        };
        let bounds = element.get_bounding_box(pos, rotation);
        let delta = element.get_ground_level_delta();
        self.pieces.push(new_piece(&element, pos, delta, rotation, bounds, self.liquid));
    }

    fn opening(&mut self, pool: &str, pos: BlockPos, direction: BlockDirection, distance: i32, adjust: Adjust) {
        let rotation = opening_rotation(direction);
        self.piece(pool, adjusted(relative(pos, direction, distance), rotation, adjust), rotation);
    }

    /// `MonumentBuilding`'s constructor and `addMainBody`: the corners first, then the core,
    /// the rooms and the source room's openings.
    fn building(&mut self) -> Vec<PoolElementStructurePiece> {
        let (mut graph, order) = RoomGraph::generate(self.random);
        graph.rooms[graph.source].claimed = true;
        let core = graph.core;
        self.piece("rooms/core", room_position(&graph, core, 2), Rotation::None);
        for room in order {
            if graph.rooms[room].claimed || graph.rooms[room].is_special() {
                continue;
            }
            for fitter in FITTERS {
                if self.fits(&graph, fitter, room) {
                    self.create(&mut graph, fitter, room);
                    self.openings(&graph, fitter, room);
                    break;
                }
            }
        }
        let source = graph.source;
        let at = room_position(&graph, source, 1);
        let open = |direction: BlockDirection| graph.rooms[source].openings[direction as usize];
        if open(WEST) {
            self.piece("openings/entrance_wall", at.add(0, 1, 3), Rotation::None);
        }
        if open(EAST) {
            self.piece("openings/entrance_wall", at.add(6, 1, 3), Rotation::None);
        }
        if open(NORTH) {
            self.piece("openings/wall_1", at.add(3, 1, 0), Rotation::None);
        }
        if open(UP) {
            self.piece("openings/floor", at.add(2, 4, 2), Rotation::None);
        }
        let rooms = std::mem::take(&mut self.pieces);
        for (pool, x, z) in [("body/ne_corner", 29, 0), ("body/nw_corner", 0, 0), ("body/se_corner", 29, 29), ("body/sw_corner", 0, 29)] {
            self.piece(pool, BlockPos::new(x, 0, z), Rotation::None);
        }
        let mut pieces = std::mem::take(&mut self.pieces);
        pieces.extend(rooms);
        pieces
    }

    fn fits(&mut self, graph: &RoomGraph, fitter: Fitter, room: usize) -> bool {
        let open = |room: usize, direction: BlockDirection| graph.rooms[room].openings[direction as usize];
        let free = |room: usize, direction: BlockDirection| !graph.rooms[graph.connection(room, direction)].claimed;
        match fitter {
            Fitter::DoubleXY => {
                open(room, EAST) && free(room, EAST) && open(room, UP) && free(room, UP) && {
                    let east = graph.connection(room, EAST);
                    open(east, UP) && free(east, UP)
                }
            }
            Fitter::DoubleYZ => {
                open(room, NORTH) && free(room, NORTH) && open(room, UP) && free(room, UP) && {
                    let north = graph.connection(room, NORTH);
                    open(north, UP) && free(north, UP)
                }
            }
            Fitter::DoubleZ => open(room, NORTH) && free(room, NORTH),
            Fitter::DoubleX => open(room, EAST) && free(room, EAST),
            Fitter::DoubleY => open(room, UP) && free(room, UP),
            Fitter::SimpleTop => ![WEST, EAST, NORTH, SOUTH, UP].into_iter().any(|direction| open(room, direction)),
            Fitter::SimplePillar => self.random.next_bool() && !open(room, DOWN) && !open(room, UP),
            Fitter::Simple => true,
        }
    }

    fn create(&mut self, graph: &mut RoomGraph, fitter: Fitter, room: usize) {
        let (pool, special, claimed) = match fitter {
            Fitter::DoubleXY => {
                let (east, up) = (graph.connection(room, EAST), graph.connection(room, UP));
                let east_up = graph.connection(east, UP);
                ("rooms/double_xy", 1, vec![room, east, up, east_up])
            }
            Fitter::DoubleYZ => {
                let (north, up) = (graph.connection(room, NORTH), graph.connection(room, UP));
                let north_up = graph.connection(north, UP);
                ("rooms/double_yz", 2, vec![room, north, up, north_up])
            }
            Fitter::DoubleZ => {
                let mut first = room;
                if !graph.rooms[room].openings[NORTH as usize] || graph.rooms[graph.connection(room, NORTH)].claimed {
                    first = graph.connection(room, SOUTH);
                }
                let north = graph.connection(first, NORTH);
                ("rooms/double_z", 2, vec![first, north])
            }
            Fitter::DoubleX => {
                let east = graph.connection(room, EAST);
                ("rooms/double_x", 1, vec![room, east])
            }
            Fitter::DoubleY => {
                let up = graph.connection(room, UP);
                ("rooms/double_y", 1, vec![room, up])
            }
            Fitter::SimpleTop => {
                ("rooms/simple_top", 1, vec![room])
            }
            Fitter::SimplePillar => {
                ("rooms/simple_pillar", 1, vec![room])
            }
            Fitter::Simple => {
                ("rooms/simple", 1, vec![room])
            }
        };
        for claimed in claimed {
            graph.rooms[claimed].claimed = true;
        }
        self.piece(pool, room_position(graph, room, special), Rotation::None);
    }

    #[allow(clippy::too_many_lines)]
    fn openings(&mut self, graph: &RoomGraph, fitter: Fitter, room: usize) {
        let open = |room: usize, direction: BlockDirection| graph.rooms[room].openings[direction as usize];
        let one = room_position(graph, room, 1);
        let two = room_position(graph, room, 2);
        match fitter {
            Fitter::DoubleX => {
                let east = graph.connection(room, EAST);
                for direction in HORIZONTAL {
                    if direction != EAST && open(room, direction) {
                        self.opening("openings/wall_3", two.add(3, 1, 11), direction, 4, X_WEST);
                    }
                    if direction != WEST && open(east, direction) {
                        self.opening("openings/wall_3", two.add(11, 1, 11), direction, 4, X_EAST);
                    }
                }
                if open(room, UP) {
                    self.piece("openings/floor", two.add(2, 4, 10), Rotation::None);
                }
                if open(east, UP) {
                    self.piece("openings/floor", two.add(10, 4, 10), Rotation::None);
                }
            }
            Fitter::DoubleXY => {
                let (east, up) = (graph.connection(room, EAST), graph.connection(room, UP));
                let up_east = graph.connection(up, EAST);
                for direction in HORIZONTAL {
                    if direction != EAST {
                        if open(room, direction) {
                            self.opening("openings/wall_3", two.add(3, 1, 11), direction, 4, X_WEST);
                        }
                        if open(up, direction) {
                            self.opening("openings/wall_3", two.add(3, 5, 11), direction, 4, X_WEST);
                        }
                    }
                    if direction != WEST {
                        if open(east, direction) {
                            self.opening("openings/wall_3", two.add(11, 1, 11), direction, 4, X_EAST);
                        }
                        if open(up_east, direction) {
                            self.opening("openings/wall_3", two.add(11, 5, 11), direction, 4, X_EAST);
                        }
                    }
                }
                if open(up, UP) {
                    self.piece("openings/floor", two.add(2, 8, 10), Rotation::None);
                }
                if open(up_east, UP) {
                    self.piece("openings/floor", two.add(10, 8, 10), Rotation::None);
                }
            }
            Fitter::DoubleY => {
                const ARCH: Adjust = [(0, 0, -2), (3, 0, 0), (1, 0, 3), (-2, 0, 1)];
                let up = graph.connection(room, UP);
                for direction in HORIZONTAL {
                    if open(room, direction) {
                        self.opening("openings/arch", one.add(3, 1, 3), direction, 4, ARCH);
                    }
                    if open(up, direction) {
                        self.opening("openings/arch", one.add(3, 5, 3), direction, 4, ARCH);
                    }
                }
                if open(up, UP) {
                    self.piece("openings/floor", one.add(2, 8, 2), Rotation::None);
                }
            }
            Fitter::DoubleYZ => {
                const LOW_SHELF: Adjust = [(-2, 0, -1), (1, 0, -1), (1, 0, 2), (0, 0, 0)];
                const HIGH_SHELF: Adjust = [(0, 0, -3), (2, 0, -2), (3, 0, 0), (0, 0, 0)];
                let (north, up) = (graph.connection(room, NORTH), graph.connection(room, UP));
                let up_north = graph.connection(up, NORTH);
                for direction in HORIZONTAL {
                    if direction != NORTH {
                        if open(room, direction) {
                            self.opening("openings/wall_3", two.add(4, 1, 12), direction, 4, Z_SOUTH);
                        }
                        if open(up, direction) {
                            self.opening("openings/wall_shelf", two.add(4, 1, 11), direction, 5, LOW_SHELF);
                        }
                    }
                    if direction != SOUTH {
                        if open(north, direction) {
                            self.opening("openings/wall_3", two.add(3, 1, 4), direction, 4, Z_NORTH);
                        }
                        if open(up_north, direction) {
                            self.opening("openings/wall_shelf", two.add(2, 1, 5), direction, 5, HIGH_SHELF);
                        }
                    }
                }
                if open(up, UP) {
                    self.piece("openings/floor", two.add(2, 8, 10), Rotation::None);
                }
                if open(up_north, UP) {
                    self.piece("openings/floor", two.add(2, 8, 2), Rotation::None);
                }
            }
            Fitter::DoubleZ => {
                let north = graph.connection(room, NORTH);
                for direction in HORIZONTAL {
                    if direction != NORTH && open(room, direction) {
                        self.opening("openings/wall_3", two.add(4, 1, 12), direction, 4, Z_SOUTH);
                    }
                    if direction != SOUTH && open(north, direction) {
                        self.opening("openings/wall_3", two.add(3, 1, 4), direction, 4, Z_NORTH);
                    }
                }
                if open(room, UP) {
                    self.piece("openings/floor", two.add(2, 4, 2), Rotation::None);
                }
                if open(north, UP) {
                    self.piece("openings/floor", two.add(2, 4, 10), Rotation::None);
                }
            }
            Fitter::SimplePillar | Fitter::Simple => {
                for direction in HORIZONTAL {
                    if open(room, direction) {
                        self.opening("openings/wall_1", one.add(3, 1, 3), direction, 3, SIMPLE);
                    }
                }
                if matches!(fitter, Fitter::Simple) && open(room, UP) {
                    self.piece("openings/floor", one.add(2, 4, 2), Rotation::None);
                }
            }
            Fitter::SimpleTop => {}
        }
    }
}

/// `getRoomPosition`.
fn room_position(graph: &RoomGraph, room: usize, special: i32) -> BlockPos {
    let index = graph.rooms[room].index;
    let (x, z, y) = (index % 5, index / 5 % 5, index / 25);
    BlockPos::new(x * 8 + 9, y * 4, -(z + special) * 8 + 1 + 35)
}

//! Native WorldPortal 0.0.13: nether portal frames whose corner blocks choose the destination.
//! Vertical (`worldportal:default`) portals only; horizontal ones keep vanilla behaviour.

use pumpkin_core::{
    server::Server,
    world::{
        BlockFlags, World,
        portal::{
            NetherPortal,
            extension::{self, PortalChoice, PortalExtension, PortalRoute},
            floor_rectangle,
        },
    },
};
use pumpkin_data::tag::Taggable;
use pumpkin_data::{
    Block,
    block_properties::{HorizontalAxis, NetherPortalLikeProperties},
};
use pumpkin_hybrid_compat::Result;
use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use pumpkin_util::math::{position::BlockPos, vector3::Vector3};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
};

const DEFAULT_MODE: &str = "worldportal:default";
const HORIZONTAL_MODE: &str = "worldportal:horizontal";
/// What WorldPortal writes when `config/worldportal-common.toml` is missing.
const DEFAULT_CONFIG: &str = include_str!("world_portals_default.toml");
const DATA_VERSION: i32 = 5023;

#[derive(Clone, Default)]
struct PortalConfig(BTreeMap<String, String>);

impl PortalConfig {
    fn field(&self, name: &str) -> Option<&str> {
        self.0
            .get(name)
            .map(String::as_str)
            .filter(|value| !value.is_empty())
    }

    /// `getFrameC1..C4` of `PortalConfig`, with its fallbacks per axis.
    fn corner(&self, slot: usize, axis: HorizontalAxis) -> Option<String> {
        let (vertical, side, x, z, corner) = match slot {
            1 => ("bottom", "left", "west", "north", "bottom"),
            2 => ("bottom", "right", "east", "south", "bottom"),
            3 => ("top", "left", "west", "north", "top"),
            _ => ("top", "right", "east", "south", "top"),
        };
        self.field(&format!("frame_{vertical}_{side}"))
            .or_else(|| match axis {
                HorizontalAxis::X => self
                    .field(&format!("frame_{vertical}_{x}"))
                    .or_else(|| self.field(&format!("frame_{corner}_x_corner"))),
                HorizontalAxis::Z => self
                    .field(&format!("frame_{vertical}_{z}"))
                    .or_else(|| self.field(&format!("frame_{corner}_z_corner"))),
            })
            .map(qualified)
    }

    fn vertical(&self) -> bool {
        self.field("mode").is_none_or(|mode| mode == DEFAULT_MODE)
    }

    fn horizontal(&self) -> bool {
        self.field("mode") == Some(HORIZONTAL_MODE)
    }

    fn destination(&self) -> Option<String> {
        self.field("destination").map(qualified)
    }
}

fn qualified(id: &str) -> String {
    if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    }
}

fn block_id(block: &Block) -> String {
    qualified(block.name)
}

/// Corner positions of a portal rectangle, `EntityMixin.setupPortal` order C1..C4.
fn corners(lower: BlockPos, axis: HorizontalAxis, width: i32, height: i32) -> [BlockPos; 4] {
    let at = |along: i32, up: i32| match axis {
        HorizontalAxis::X => lower.offset(Vector3::new(along, up, 0)),
        HorizontalAxis::Z => lower.offset(Vector3::new(0, up, along)),
    };
    [at(width, -1), at(-1, -1), at(width, height), at(-1, height)]
}

/// Corner positions of a floor portal along X and Z, in the same C1..C4 order.
fn floor_corners(lower: BlockPos, width: i32, depth: i32) -> [BlockPos; 4] {
    let at = |x: i32, z: i32| lower.offset(Vector3::new(x, 0, z));
    [at(width, -1), at(-1, -1), at(width, depth), at(-1, depth)]
}

/// A portal as WorldPortal reads it: rectangle, cells, corners and block.
struct Shape {
    lower: BlockPos,
    cells: Vec<BlockPos>,
    corners: [BlockPos; 4],
    axis: HorizontalAxis,
    floor: bool,
    block: String,
}

impl Shape {
    fn vertical(world: &World, entry: BlockPos) -> Option<Self> {
        let state = world.get_block_state_id(&entry);
        let axis = NetherPortalLikeProperties::from_state_id(state).axis;
        let portal = NetherPortal::get_on_axis(world, &entry, axis)?;
        let lower = portal.lower_corner();
        let (width, height) = (portal.width() as i32, portal.height() as i32);
        let cells = (0..width)
            .flat_map(|along| (0..height).map(move |up| (along, up)))
            .map(|(along, up)| match axis {
                HorizontalAxis::X => lower.offset(Vector3::new(along, up, 0)),
                HorizontalAxis::Z => lower.offset(Vector3::new(0, up, along)),
            })
            .collect();
        Some(Self {
            lower,
            cells,
            corners: corners(lower, axis, width, height),
            axis,
            floor: false,
            block: block_id(world.get_block(&entry)),
        })
    }

    fn floor(world: &World, entry: BlockPos) -> Self {
        let (lower, width, depth) = floor_rectangle(world, entry);
        let (width, depth) = (width as i32, depth as i32);
        let cells = (0..width)
            .flat_map(|x| (0..depth).map(move |z| lower.offset(Vector3::new(x, 0, z))))
            .collect();
        Self {
            lower,
            cells,
            corners: floor_corners(lower, width, depth),
            axis: HorizontalAxis::X,
            floor: true,
            block: block_id(world.get_block(&entry)),
        }
    }

    fn at(world: &World, entry: BlockPos) -> Option<Self> {
        if world.get_block(&entry) == &Block::END_PORTAL {
            Some(Self::floor(world, entry))
        } else {
            Self::vertical(world, entry)
        }
    }

    /// Blocks around the edge cells of a floor portal, without its corners.
    fn floor_ring(&self) -> Vec<BlockPos> {
        let (Some(first), Some(last)) = (self.cells.first(), self.cells.last()) else {
            return Vec::new();
        };
        let (x0, z0, x1, z1, y) = (first.0.x, first.0.z, last.0.x, last.0.z, first.0.y);
        let mut ring = Vec::new();
        for x in x0..=x1 {
            ring.push(BlockPos::new(x, y, z0 - 1));
            ring.push(BlockPos::new(x, y, z1 + 1));
        }
        for z in z0..=z1 {
            ring.push(BlockPos::new(x0 - 1, y, z));
            ring.push(BlockPos::new(x1 + 1, y, z));
        }
        ring
    }
}

#[derive(Default)]
struct PortalData {
    blocks: HashMap<BlockPos, String>,
    dimensions: HashMap<BlockPos, String>,
}

struct Trip {
    config: PortalConfig,
}

struct WorldPortals {
    /// Config entries, then datapack entries that replace them by id.
    configs: BTreeMap<String, PortalConfig>,
    data: Mutex<HashMap<String, PortalData>>,
}

static INSTALLED: OnceLock<()> = OnceLock::new();

pub(super) fn install(jar_portals: BTreeMap<String, Value>) -> Result<()> {
    let config_path = PathBuf::from("config/worldportal-common.toml");
    if !config_path.exists() {
        std::fs::create_dir_all("config")?;
        std::fs::write(&config_path, DEFAULT_CONFIG)?;
    }
    // shortcut: the config file is not re-read, its defaults are used; read it when edited configs matter.
    let mut configs = default_configs();
    for (id, value) in jar_portals {
        let object = value
            .as_object()
            .ok_or("worldportal: se esperaba un objeto")?;
        let mut fields = BTreeMap::new();
        for (key, field) in object {
            if let Some(text) = field.as_str() {
                fields.insert(key.clone(), text.to_owned());
            }
        }
        configs.insert(id, PortalConfig(fields));
    }
    extension::install(Box::new(WorldPortals {
        configs,
        data: Mutex::new(HashMap::new()),
    }))?;
    INSTALLED.set(()).ok();
    Ok(())
}

fn default_configs() -> BTreeMap<String, PortalConfig> {
    let entry = PortalConfig(BTreeMap::from(
        [
            ("frame_top_right", "minecraft:gold_block"),
            ("frame_top_left", "minecraft:iron_block"),
            ("frame_bottom_right", "minecraft:iron_block"),
            ("frame_bottom_left", "minecraft:gold_block"),
            ("mode", DEFAULT_MODE),
            ("destination", "worldportal:dimension"),
        ]
        .map(|(key, value)| (key.to_owned(), value.to_owned())),
    ));
    BTreeMap::from([
        ("worldportal:default".to_owned(), entry.clone()),
        ("worldportal:horizontal".to_owned(), entry),
    ])
}

/// Loads every world's portal data, writing the empty file WorldPortal saves for each level.
pub(super) fn open(server: &Server) -> Result<()> {
    if INSTALLED.get().is_none() {
        return Ok(());
    }
    for world in server.worlds.load().iter() {
        let path = data_path(world.dimension.minecraft_name);
        if !path.exists() {
            write_data(&path, &PortalData::default())?;
        }
    }
    Ok(())
}

/// The data of one dimension, read from its file the first time it is needed.
fn data_of<'a>(all: &'a mut HashMap<String, PortalData>, dimension: &str) -> &'a mut PortalData {
    all.entry(dimension.to_owned()).or_insert_with(|| {
        let path = data_path(dimension);
        if !path.exists() {
            return PortalData::default();
        }
        read_data(&path).unwrap_or_else(|error| {
            tracing::error!("worldportal: {error}");
            PortalData::default()
        })
    })
}

fn data_path(dimension: &str) -> PathBuf {
    let (namespace, path) = dimension
        .split_once(':')
        .unwrap_or(("minecraft", dimension));
    PathBuf::from(format!(
        "world/dimensions/{namespace}/{path}/data/worldportal/portals.dat"
    ))
}

fn read_data(path: &PathBuf) -> Result<PortalData> {
    let file = std::io::Cursor::new(std::fs::read(path)?);
    let root = pumpkin_nbt::nbt_compress::read_gzip_compound_tag(file)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let mut data = PortalData::default();
    let Some(body) = root.get_compound("data") else {
        return Ok(data);
    };
    for (list, key, target) in [
        ("Blocks", "Block", &mut data.blocks),
        ("Dimensions", "Dimension", &mut data.dimensions),
    ] {
        for entry in body.get_list(list).unwrap_or_default() {
            let NbtTag::Compound(entry) = entry else {
                continue;
            };
            if let (Some(x), Some(y), Some(z), Some(id)) = (
                entry.get_int("PosX"),
                entry.get_int("PosY"),
                entry.get_int("PosZ"),
                entry.get_string(key),
            ) {
                target.insert(BlockPos::new(x, y, z), id.to_owned());
            }
        }
    }
    Ok(data)
}

fn write_data(path: &PathBuf, data: &PortalData) -> Result<()> {
    let list = |entries: &HashMap<BlockPos, String>, key: &str| {
        entries
            .iter()
            .map(|(pos, id)| {
                let mut entry = NbtCompound::new();
                entry.put_int("PosX", pos.0.x);
                entry.put_int("PosY", pos.0.y);
                entry.put_int("PosZ", pos.0.z);
                entry.put_string(key, id.clone());
                NbtTag::Compound(entry)
            })
            .collect::<Vec<_>>()
    };
    let mut body = NbtCompound::new();
    body.put_list("Blocks", list(&data.blocks, "Block"));
    body.put_list("Dimensions", list(&data.dimensions, "Dimension"));
    let mut root = NbtCompound::new();
    root.put("data", NbtTag::Compound(body));
    root.put_int("DataVersion", DATA_VERSION);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let bytes = pumpkin_nbt::nbt_compress::write_gzip_compound_tag_to_bytes(root)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    std::fs::write(path, bytes)?;
    Ok(())
}

impl WorldPortals {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, PortalData>> {
        self.data
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn save(&self, dimension: &str, data: &PortalData) {
        if let Err(error) = write_data(&data_path(dimension), data) {
            tracing::error!("worldportal: {error}");
        }
    }

    /// Configs of the shape's mode whose corners match its blocks; empty slots match anything.
    fn matching(&self, world: &World, shape: &Shape) -> Vec<(&String, &PortalConfig)> {
        let blocks = shape.corners.map(|pos| block_id(world.get_block(&pos)));
        self.configs
            .iter()
            .filter(|(_, config)| {
                if shape.floor {
                    config.horizontal()
                } else {
                    config.vertical()
                }
            })
            .filter(|(_, config)| {
                (1..=4).all(|slot| {
                    config
                        .corner(slot, shape.axis)
                        .is_none_or(|target| target == blocks[slot - 1])
                })
            })
            .collect()
    }

    /// The `Arc` of a world the engine handed over by reference.
    fn shared(world: &World) -> Option<Arc<World>> {
        let server = world.server.upgrade()?;
        server
            .worlds
            .load()
            .iter()
            .find(|candidate| std::ptr::eq(candidate.as_ref(), world))
            .cloned()
    }
}

impl PortalExtension for WorldPortals {
    fn lights_portals(&self, _world: &World) -> bool {
        // `BaseFireBlockLMixin`: any vertical config lights portals in every dimension.
        self.configs.values().any(PortalConfig::vertical)
    }

    fn route(&self, world: &Arc<World>, entry: BlockPos) -> PortalChoice {
        let current = world.dimension.minecraft_name;
        let floor = world.get_block(&entry) == &Block::END_PORTAL;
        // `EntityMixin.setupPortal`: an unmatched portal is vanilla only for a nether portal in the
        // Overworld or the Nether.
        let vanilla = || {
            if !floor && (current == "minecraft:overworld" || current == "minecraft:the_nether") {
                PortalChoice::Vanilla
            } else {
                PortalChoice::Blocked
            }
        };
        let Some(shape) = Shape::at(world, entry) else {
            return vanilla();
        };
        let lower = shape.lower;
        let mut candidates = self.matching(world, &shape);
        let route = |config: &PortalConfig, destination: String| {
            PortalChoice::Route(PortalRoute {
                destination,
                data: Arc::new(Trip {
                    config: config.clone(),
                }),
            })
        };
        if !candidates.is_empty() {
            let mut all = self.lock();
            let data = data_of(&mut all, current);
            for cell in &shape.cells {
                data.blocks.insert(*cell, shape.block.clone());
            }
            let returning = candidates
                .iter()
                .find(|(_, config)| config.destination().as_deref() == Some(current))
                .map(|(_, config)| (*config).clone());
            if let Some(config) = &returning {
                if let Some(back) = data.dimensions.get(&lower).cloned() {
                    self.save(current, data);
                    return route(config, back);
                }
                // A stale return entry within 128 blocks moves to this portal.
                let stale = data
                    .dimensions
                    .iter()
                    .filter(|(pos, _)| {
                        let (dx, dy, dz) = (
                            i64::from(pos.0.x - entry.0.x),
                            i64::from(pos.0.y - entry.0.y),
                            i64::from(pos.0.z - entry.0.z),
                        );
                        dx * dx + dy * dy + dz * dz <= 128 * 128
                            && !matches!(
                                world.get_block(pos),
                                b if b == &Block::NETHER_PORTAL || b == &Block::END_PORTAL
                            )
                    })
                    .map(|(pos, back)| (*pos, back.clone()))
                    // shortcut: the lowest position wins; Fabric scans in a per-run order. Matters only with several stale entries.
                    .min_by_key(|(pos, _)| (pos.0.x, pos.0.y, pos.0.z));
                if let Some((pos, back)) = stale {
                    data.dimensions.remove(&pos);
                    data.dimensions.insert(lower, back.clone());
                    self.save(current, data);
                    return route(config, back);
                }
            }
            self.save(current, data);
        }
        candidates.retain(|(_, config)| config.destination().as_deref() != Some(current));
        // shortcut: the first candidate in id order is taken; Fabric picks one at random when several match.
        if let Some((_, config)) = candidates.first()
            && let Some(destination) = config.destination()
        {
            return route(config, destination);
        }
        vanilla()
    }

    fn accepts_exit(
        &self,
        world: &World,
        route: Option<&PortalRoute>,
        lower: BlockPos,
        axis: HorizontalAxis,
        width: u32,
        height: u32,
    ) -> bool {
        let (width, height) = (width as i32, height as i32);
        let blocks = corners(lower, axis, width, height).map(|pos| block_id(world.get_block(&pos)));
        match route.and_then(|route| route.data.downcast_ref::<Trip>()) {
            Some(trip) => (1..=4).all(|slot| {
                trip.config
                    .corner(slot, axis)
                    .is_some_and(|target| target == blocks[slot - 1])
            }),
            None => {
                let shape = Shape {
                    lower,
                    cells: Vec::new(),
                    corners: corners(lower, axis, width, height),
                    axis,
                    floor: false,
                    block: String::new(),
                };
                self.matching(world, &shape).is_empty()
            }
        }
    }

    fn exit_built(
        &self,
        world: &Arc<World>,
        route: Option<&PortalRoute>,
        lower: BlockPos,
        axis: HorizontalAxis,
        fallback: bool,
    ) {
        let Some(trip) = route.and_then(|route| route.data.downcast_ref::<Trip>()) else {
            return;
        };
        let obsidian = Block::OBSIDIAN.default_state.id;
        let at = |x: i32, y: i32, z: i32| lower.offset(Vector3::new(x, y, z));
        let corner_positions = if trip.config.horizontal() {
            // `PortalForcerLMixin`: the vanilla frame laid flat, with end portal blocks inside.
            if fallback {
                for side in -1..=1 {
                    for along in 0..=1 {
                        for up in -1..=2 {
                            let state = if up < 0 {
                                obsidian
                            } else {
                                Block::AIR.default_state.id
                            };
                            world.set_block_state(
                                &at(along, up, side + 1),
                                state,
                                BlockFlags::NOTIFY_ALL,
                            );
                        }
                    }
                }
            }
            for along in -1..=2 {
                for depth in -1..=3 {
                    if along == -1 || along == 2 || depth == -1 || depth == 3 {
                        world.set_block_state(
                            &at(along, 0, depth),
                            obsidian,
                            BlockFlags::NOTIFY_ALL,
                        );
                    }
                }
            }
            for along in 0..=1 {
                for depth in 0..=2 {
                    world.set_block_state(
                        &at(along, 0, depth),
                        Block::END_PORTAL.default_state.id,
                        BlockFlags::NOTIFY_LISTENERS | BlockFlags::UPDATE_KNOWN_SHAPE,
                    );
                }
            }
            floor_corners(lower, 2, 3)
        } else {
            corners(lower, axis, 2, 3)
        };
        for (slot, pos) in corner_positions.into_iter().enumerate() {
            if let Some(id) = trip.config.corner(slot + 1, axis) {
                let state = Block::from_name(&id)
                    .map_or(Block::AIR.default_state.id, |block| block.default_state.id);
                world.set_block_state(&pos, state, BlockFlags::NOTIFY_ALL);
            }
        }
    }

    fn arrived(
        &self,
        from: &World,
        to: &Arc<World>,
        route: Option<&PortalRoute>,
        position: Vector3<f64>,
    ) {
        let Some(trip) = route.and_then(|route| route.data.downcast_ref::<Trip>()) else {
            return;
        };
        let destination = to.dimension.minecraft_name;
        if trip.config.destination().as_deref() != Some(destination) {
            return;
        }
        let landing = BlockPos::new(
            position.x.floor() as i32,
            position.y.floor() as i32,
            position.z.floor() as i32,
        );
        let block = to.get_block(&landing);
        if block != &Block::NETHER_PORTAL && block != &Block::END_PORTAL {
            return;
        }
        let Some(shape) = Shape::at(to, landing) else {
            return;
        };
        let mut all = self.lock();
        let data = data_of(&mut all, destination);
        for cell in &shape.cells {
            data.blocks.insert(*cell, shape.block.clone());
        }
        data.dimensions
            .insert(shape.lower, from.dimension.minecraft_name.to_owned());
        self.save(destination, data);
    }

    fn portal_broken(&self, world: &World, position: BlockPos) {
        let dimension = world.dimension.minecraft_name;
        let mut all = self.lock();
        let data = data_of(&mut all, dimension);
        if data.blocks.remove(&position).is_some() {
            self.save(dimension, data);
        }
    }

    fn lights_floor(&self, world: &Arc<World>, fire: BlockPos) -> bool {
        // `BaseFireBlockMixin`: a horizontal config leading elsewhere lets fire fill an obsidian
        // ring with end portal blocks; the corners are not checked here.
        let current = world.dimension.minecraft_name;
        if !self
            .configs
            .values()
            .any(|config| config.horizontal() && config.destination().as_deref() != Some(current))
        {
            return false;
        }
        let block = |pos: BlockPos| world.get_block(&pos);
        let obsidian = |pos: BlockPos| block(pos) == &Block::OBSIDIAN;
        let empty = |pos: BlockPos| {
            let state = world.get_block_state(&pos);
            state.is_air()
                || block(pos).has_tag(&pumpkin_data::tag::Block::MINECRAFT_FIRE)
                || block(pos) == &Block::END_PORTAL
        };
        let step = |pos: BlockPos, dx: i32, dz: i32| pos.offset(Vector3::new(dx, 0, dz));
        let mut start = fire;
        loop {
            if (start.0.x - fire.0.x).abs() > 21 || (start.0.z - fire.0.z).abs() > 21 {
                return false;
            }
            if empty(step(start, 0, -1)) {
                start = step(start, 0, -1);
                continue;
            }
            if !obsidian(step(start, 0, -1)) {
                return false;
            }
            if empty(step(start, -1, 0)) {
                start = step(start, -1, 0);
                continue;
            }
            if !obsidian(step(start, -1, 0)) {
                return false;
            }
            break;
        }
        let mut south = 1;
        for i in 1..=21 {
            let cell = step(start, 0, i);
            if !empty(cell) {
                if !obsidian(cell) {
                    return false;
                }
                break;
            }
            if !obsidian(step(cell, -1, 0)) {
                return false;
            }
            south += 1;
        }
        let mut east = 1;
        for i in 1..=21 {
            let cell = step(start, i, 0);
            if !empty(cell) {
                if !obsidian(cell) {
                    return false;
                }
                break;
            }
            if !obsidian(step(cell, 0, -1)) {
                return false;
            }
            east += 1;
        }
        if !((south >= 3 || east >= 2) && (south >= 2 || east >= 3)) {
            return false;
        }
        for x in 1..east {
            for z in 1..south {
                let cell = step(start, x, z);
                if (x == east - 1 && !obsidian(step(cell, 1, 0)))
                    || (z == south - 1 && !obsidian(step(cell, 0, 1)))
                    || !empty(cell)
                {
                    return false;
                }
            }
        }
        let mut all = self.lock();
        let data = data_of(&mut all, current);
        for x in 0..east {
            for z in 0..south {
                let cell = step(start, x, z);
                world.set_block_state(
                    &cell,
                    Block::END_PORTAL.default_state.id,
                    BlockFlags::NOTIFY_LISTENERS | BlockFlags::UPDATE_KNOWN_SHAPE,
                );
                data.blocks.insert(cell, "minecraft:end_portal".to_owned());
            }
        }
        self.save(current, data);
        true
    }

    fn floor_portal(&self, world: &World, position: BlockPos) -> bool {
        // `EndPortalBlockMixin`: an end portal rectangle walled in by obsidian travels like a
        // nether portal; any other end portal stays vanilla.
        Shape::floor(world, position)
            .floor_ring()
            .iter()
            .all(|pos| world.get_block(pos) == &Block::OBSIDIAN)
    }

    fn floor_portal_updated(&self, world: &World, position: BlockPos) -> bool {
        // `BlockBehaviourMixin`: an obsidian ring with a gap empties the whole floor portal.
        let shape = Shape::floor(world, position);
        let ring = shape.floor_ring();
        let incomplete = ring.iter().any(|pos| world.get_block_state(pos).is_air());
        let custom = ring
            .iter()
            .any(|pos| world.get_block(pos) == &Block::OBSIDIAN);
        if !(incomplete && custom) {
            return false;
        }
        let dimension = world.dimension.minecraft_name;
        if let Some(shared) = Self::shared(world) {
            for cell in shape.cells.iter().filter(|cell| **cell != position) {
                shared.set_block_state(
                    cell,
                    Block::AIR.default_state.id,
                    BlockFlags::NOTIFY_LISTENERS | BlockFlags::UPDATE_KNOWN_SHAPE,
                );
            }
        }
        let mut all = self.lock();
        let data = data_of(&mut all, dimension);
        for cell in &shape.cells {
            data.blocks.remove(cell);
        }
        self.save(dimension, data);
        true
    }

    fn floor_route(&self, route: Option<&PortalRoute>) -> bool {
        route
            .and_then(|route| route.data.downcast_ref::<Trip>())
            .is_some_and(|trip| trip.config.horizontal())
    }

    fn floor_exit(
        &self,
        world: &World,
        route: Option<&PortalRoute>,
        target: BlockPos,
        radius: i32,
    ) -> Option<(BlockPos, u32, u32)> {
        let trip = route.and_then(|route| route.data.downcast_ref::<Trip>())?;
        let dimension = world.dimension.minecraft_name;
        // `PortalForcerLMixin` scans recorded blocks in chunks numbered like the target's block
        // coordinates, so it only finds portals near the world origin.
        let reach = radius / 16 + 1;
        let mut all = self.lock();
        let data = data_of(&mut all, dimension);
        let mut stale = Vec::new();
        let mut best: Option<(BlockPos, i64)> = None;
        for (pos, id) in &data.blocks {
            if id == "minecraft:nether_portal"
                || ((pos.0.x >> 4) - target.0.x).abs() > reach
                || ((pos.0.z >> 4) - target.0.z).abs() > reach
            {
                continue;
            }
            if &block_id(world.get_block(pos)) != id {
                stale.push(*pos);
                continue;
            }
            if (pos.0.x - target.0.x).abs() > radius || (pos.0.z - target.0.z).abs() > radius {
                continue;
            }
            let shape = Shape::floor(world, *pos);
            let corners_match = shape.corners.iter().enumerate().all(|(slot, corner)| {
                trip.config
                    .corner(slot + 1, HorizontalAxis::X)
                    .is_some_and(|target| target == block_id(world.get_block(corner)))
            });
            if !corners_match {
                continue;
            }
            let (dx, dy, dz) = (
                i64::from(pos.0.x - target.0.x),
                i64::from(pos.0.y - target.0.y),
                i64::from(pos.0.z - target.0.z),
            );
            let distance = dx * dx + dy * dy + dz * dz;
            if best.is_none_or(|(best_pos, best_distance)| {
                (distance, pos.0.y) < (best_distance, best_pos.0.y)
            }) {
                best = Some((*pos, distance));
            }
        }
        if !stale.is_empty() {
            for pos in stale {
                data.blocks.remove(&pos);
            }
            self.save(dimension, data);
        }
        let (pos, _) = best?;
        let (lower, width, depth) = floor_rectangle(world, pos);
        Some((lower, width, depth))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_follow_the_mixin_offsets() {
        let lower = BlockPos::new(1, 201, 0);
        assert_eq!(
            corners(lower, HorizontalAxis::X, 2, 3),
            [
                BlockPos::new(3, 200, 0),
                BlockPos::new(0, 200, 0),
                BlockPos::new(3, 204, 0),
                BlockPos::new(0, 204, 0),
            ]
        );
        let config = PortalConfig(BTreeMap::from([
            ("frame_bottom_left".to_owned(), "cobblestone".to_owned()),
            (
                "frame_top_x_corner".to_owned(),
                "minecraft:sandstone".to_owned(),
            ),
        ]));
        assert_eq!(
            config.corner(1, HorizontalAxis::X).as_deref(),
            Some("minecraft:cobblestone")
        );
        assert_eq!(
            config.corner(4, HorizontalAxis::X).as_deref(),
            Some("minecraft:sandstone")
        );
        assert_eq!(config.corner(4, HorizontalAxis::Z), None);
        assert_eq!(config.corner(2, HorizontalAxis::X), None);
    }
}

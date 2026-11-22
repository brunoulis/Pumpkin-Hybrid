//! Native WorldPortal 0.0.13: nether portal frames whose corner blocks choose the destination.
//! Vertical (`worldportal:default`) portals only; horizontal ones keep vanilla behaviour.

use pumpkin_core::{
    server::Server,
    world::{
        BlockFlags, World,
        portal::{
            NetherPortal,
            extension::{self, PortalChoice, PortalExtension, PortalRoute},
        },
    },
};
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

    /// Configs whose four corners match the blocks around the portal; empty slots match anything.
    fn matching(
        &self,
        world: &World,
        lower: BlockPos,
        axis: HorizontalAxis,
        width: i32,
        height: i32,
    ) -> Vec<(&String, &PortalConfig)> {
        let blocks = corners(lower, axis, width, height).map(|pos| block_id(world.get_block(&pos)));
        self.configs
            .iter()
            .filter(|(_, config)| config.vertical())
            .filter(|(_, config)| {
                (1..=4).all(|slot| {
                    config
                        .corner(slot, axis)
                        .is_none_or(|target| target == blocks[slot - 1])
                })
            })
            .collect()
    }
}

impl PortalExtension for WorldPortals {
    fn lights_portals(&self, _world: &World) -> bool {
        // `BaseFireBlockLMixin`: any vertical config lights portals in every dimension.
        self.configs.values().any(PortalConfig::vertical)
    }

    fn route(&self, world: &Arc<World>, entry: BlockPos) -> PortalChoice {
        let state = world.get_block_state_id(&entry);
        let axis = NetherPortalLikeProperties::from_state_id(state).axis;
        let current = world.dimension.minecraft_name;
        let vanilla = || {
            if current == "minecraft:overworld" || current == "minecraft:the_nether" {
                PortalChoice::Vanilla
            } else {
                PortalChoice::Blocked
            }
        };
        let Some(portal) = NetherPortal::get_on_axis(world, &entry, axis) else {
            return vanilla();
        };
        let lower = portal.lower_corner();
        let (width, height) = (portal.width() as i32, portal.height() as i32);
        let mut candidates = self.matching(world, lower, axis, width, height);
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
            for along in 0..width {
                for up in 0..height {
                    let cell = match axis {
                        HorizontalAxis::X => lower.offset(Vector3::new(along, up, 0)),
                        HorizontalAxis::Z => lower.offset(Vector3::new(0, up, along)),
                    };
                    data.blocks
                        .insert(cell, "minecraft:nether_portal".to_owned());
                }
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
            None => self.matching(world, lower, axis, width, height).is_empty(),
        }
    }

    fn exit_built(
        &self,
        world: &Arc<World>,
        route: Option<&PortalRoute>,
        lower: BlockPos,
        axis: HorizontalAxis,
    ) {
        let Some(trip) = route.and_then(|route| route.data.downcast_ref::<Trip>()) else {
            return;
        };
        for (slot, pos) in corners(lower, axis, 2, 3).into_iter().enumerate() {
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
        if block != &Block::NETHER_PORTAL {
            return;
        }
        let state = to.get_block_state_id(&landing);
        let axis = NetherPortalLikeProperties::from_state_id(state).axis;
        let Some(portal) = NetherPortal::get_on_axis(to, &landing, axis) else {
            return;
        };
        let lower = portal.lower_corner();
        let mut all = self.lock();
        let data = data_of(&mut all, destination);
        for along in 0..portal.width() as i32 {
            for up in 0..portal.height() as i32 {
                let cell = match axis {
                    HorizontalAxis::X => lower.offset(Vector3::new(along, up, 0)),
                    HorizontalAxis::Z => lower.offset(Vector3::new(0, up, along)),
                };
                data.blocks.insert(cell, block_id(block));
            }
        }
        data.dimensions
            .insert(lower, from.dimension.minecraft_name.to_owned());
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

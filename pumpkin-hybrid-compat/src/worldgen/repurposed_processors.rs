//! Repurposed Structures 7.8.4's 27 structure processors, with their codecs' fields, defaults
//! and ranges. The host runs them.

use serde::Deserialize;

use super::{MaterialBlock, density::resource_id, jigsaw_resources::FabricProcessor};
use crate::Result;

/// `processor_type` of the wrapper the list reader puts each of the mod's processors in.
pub const WRAPPER: &str = "repurposed_structures:any";
const NAMESPACE: &str = "repurposed_structures:";

/// Wraps each Repurposed Structures processor of a list, a delegate or a list of delegates as
/// `{"processor_type": WRAPPER, "rs": …}`, so the vanilla reader's tag finds one variant.
pub fn wrap(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Array(items) => items.iter_mut().for_each(wrap),
        serde_json::Value::Object(object) => {
            if let Some(processors) = object.get_mut("processors") {
                wrap(processors);
            }
            for nested in ["delegate", "delegates"] {
                if let Some(inner) = object.get_mut(nested) {
                    wrap(inner);
                }
            }
            let repurposed = object
                .get("processor_type")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|kind| kind.starts_with(NAMESPACE) && kind != WRAPPER);
            if repurposed {
                let inner = std::mem::take(object);
                object.insert("processor_type".to_owned(), WRAPPER.into());
                object.insert("rs".to_owned(), serde_json::Value::Object(inner));
            }
        }
        _ => {}
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct WeightedBlock {
    pub block: String,
    pub weight: i32,
}

#[derive(Clone, Deserialize)]
pub struct PillarReplacement {
    pub trigger: MaterialBlock,
    pub replacement: MaterialBlock,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct LightRange {
    pub min_inclusive: i32,
    pub max_inclusive: i32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

fn empty_list() -> String {
    "minecraft:empty".to_owned()
}
const fn thousand() -> i32 {
    1000
}
const fn down() -> Direction {
    Direction::Down
}
fn world_surface_wg() -> String {
    "WORLD_SURFACE_WG".to_owned()
}
const fn twenty() -> i32 {
    20
}
const fn six() -> i32 {
    6
}
const fn eight_hundred() -> i32 {
    800
}
const fn two_hundred() -> i32 {
    200
}
const fn sixteen() -> i32 {
    16
}
const fn four() -> i32 {
    4
}
fn air() -> MaterialBlock {
    MaterialBlock::Name("minecraft:air".to_owned())
}

#[derive(Deserialize)]
#[serde(tag = "processor_type")]
pub enum RepurposedProcessor {
    #[serde(rename = "repurposed_structures:air_processor")]
    Air {
        #[serde(default)]
        ignore_block: Vec<String>,
    },
    #[serde(rename = "repurposed_structures:block_removal_post_processor")]
    BlockRemovalPost {
        #[serde(default)]
        remove_blocks: Vec<String>,
    },
    #[serde(rename = "repurposed_structures:bottom_pillar_processor")]
    BottomPillar {
        #[serde(default = "empty_list")]
        pillar_processor_list: String,
        #[serde(default = "thousand")]
        pillar_length: i32,
        #[serde(default)]
        forced_placement: bool,
    },
    #[serde(rename = "repurposed_structures:structure_surface_processor")]
    StructureSurface {
        delegate: Box<FabricProcessor>,
        #[serde(default)]
        allow_void_sides: bool,
    },
    #[serde(rename = "repurposed_structures:close_off_air_sources_processor")]
    CloseOffAirSources {
        weighted_list_of_replacement_blocks: Vec<WeightedBlock>,
    },
    #[serde(rename = "repurposed_structures:close_off_fluid_sources_processor")]
    CloseOffFluidSources {
        weighted_list_of_replacement_blocks: Vec<WeightedBlock>,
        #[serde(default)]
        ignore_down: bool,
        #[serde(default)]
        if_air_in_world: bool,
    },
    #[serde(rename = "repurposed_structures:coral_alive_dead_processor")]
    CoralAliveDead {},
    #[serde(rename = "repurposed_structures:end_gateway_processor")]
    EndGateway { exit_position: Option<[i32; 3]> },
    #[serde(rename = "repurposed_structures:fill_end_portal_frame_processor")]
    FillEndPortalFrame { probability_per_block: f32 },
    #[serde(rename = "repurposed_structures:flood_with_water_processor")]
    FloodWithWater { flood_level: i32 },
    #[serde(rename = "repurposed_structures:force_place_mushroom_blocks_processor")]
    ForcePlaceMushroomBlocks {},
    #[serde(rename = "repurposed_structures:mineshaft_sky_view_processor")]
    MineshaftSkyView {},
    #[serde(rename = "repurposed_structures:noise_replace_with_properties_processor")]
    NoiseReplace {
        input_block: String,
        output_block: String,
        threshold: f32,
        xz_scale: f32,
        y_scale: f32,
    },
    #[serde(rename = "repurposed_structures:piece_chance_replace_block_processor")]
    PieceChanceReplace {
        input_block: String,
        output_block: MaterialBlock,
        probability: f32,
        seed_random_addition: i32,
    },
    #[serde(rename = "repurposed_structures:pillar_processor")]
    Pillar {
        pillar_trigger_and_replacements: Vec<PillarReplacement>,
        #[serde(default = "empty_list")]
        pillar_processor_list: String,
        #[serde(default = "down")]
        direction: Direction,
        original_replaced_block: Option<MaterialBlock>,
        #[serde(default = "thousand")]
        pillar_length: i32,
        #[serde(default)]
        forced_placement: bool,
    },
    #[serde(rename = "repurposed_structures:post_process_list_processor")]
    PostProcessList { delegates: Vec<FabricProcessor> },
    #[serde(rename = "repurposed_structures:random_replace_with_properties_processor")]
    RandomReplace {
        input_block: String,
        output_block: Option<String>,
        #[serde(default)]
        output_blocks: Vec<String>,
        probability: f32,
    },
    #[serde(rename = "repurposed_structures:remove_floating_blocks_processor")]
    RemoveFloatingBlocks {},
    #[serde(rename = "repurposed_structures:spawner_randomizing_processor")]
    SpawnerRandomizing {
        rs_spawner_identifier: String,
        valid_block_light_level: Option<LightRange>,
        valid_sky_light_level: Option<LightRange>,
        #[serde(default = "twenty")]
        delay: i32,
        #[serde(default = "six")]
        max_nearby_entities: i32,
        #[serde(default = "eight_hundred")]
        max_spawn_delay: i32,
        #[serde(default = "two_hundred")]
        min_spawn_delay: i32,
        #[serde(default = "sixteen")]
        required_player_range: i32,
        #[serde(default = "four")]
        spawn_count: i32,
        #[serde(default = "four")]
        spawn_range: i32,
        #[serde(default = "air")]
        spawner_replacement_block: MaterialBlock,
    },
    #[serde(rename = "repurposed_structures:structure_void_processor")]
    StructureVoid {},
    #[serde(rename = "repurposed_structures:super_gravity_processor")]
    SuperGravity {
        #[serde(default = "world_surface_wg")]
        heightmap: String,
        #[serde(default)]
        offset: i32,
        #[serde(default)]
        ignore_block: Vec<String>,
        #[serde(default)]
        require_water_surface: bool,
    },
    #[serde(rename = "repurposed_structures:replace_air_only_processor")]
    ReplaceAirOnly {
        #[serde(default)]
        blocks_to_always_place: Vec<MaterialBlock>,
    },
    #[serde(rename = "repurposed_structures:replace_liquids_only_processor")]
    ReplaceLiquidsOnly {
        #[serde(default)]
        blocks_to_always_place: Vec<MaterialBlock>,
    },
    #[serde(rename = "repurposed_structures:waterlogging_when_replacing_water_processor")]
    WaterlogWhenReplacingWater {},
    #[serde(rename = "repurposed_structures:wall_vine_post_processor")]
    WallVinePost { probability: f32 },
    #[serde(rename = "repurposed_structures:ceiling_vine_post_processor")]
    CeilingVinePost {
        probability: f32,
        blockstate: MaterialBlock,
    },
    #[serde(rename = "repurposed_structures:tick_blocks_processor")]
    TickBlocks {
        #[serde(default)]
        blocks_to_tick: Vec<String>,
    },
}

impl RepurposedProcessor {
    /// The codecs' ranges, and the identifiers in full.
    pub(super) fn validate(&mut self) -> Result<()> {
        let unit = |value: f32| (0.0..=1.0).contains(&value);
        let ids = |list: &mut Vec<String>| -> Result<()> {
            for id in list {
                *id = resource_id(id)?;
            }
            Ok(())
        };
        match self {
            Self::Air { ignore_block: list }
            | Self::BlockRemovalPost { remove_blocks: list }
            | Self::TickBlocks { blocks_to_tick: list } => ids(list)?,
            Self::BottomPillar {
                pillar_processor_list,
                ..
            } => *pillar_processor_list = resource_id(pillar_processor_list)?,
            Self::Pillar {
                pillar_processor_list,
                ..
            } => *pillar_processor_list = resource_id(pillar_processor_list)?,
            Self::StructureSurface { delegate, .. } => delegate.validate()?,
            Self::PostProcessList { delegates } => {
                for delegate in delegates {
                    delegate.validate()?;
                }
            }
            Self::CloseOffAirSources {
                weighted_list_of_replacement_blocks: list,
            }
            | Self::CloseOffFluidSources {
                weighted_list_of_replacement_blocks: list,
                ..
            } => {
                for entry in list {
                    if entry.weight < 1 {
                        return Err("repurposed_structures: weight fuera de 1..".into());
                    }
                    entry.block = resource_id(&entry.block)?;
                }
            }
            Self::NoiseReplace {
                input_block,
                output_block,
                threshold,
                ..
            } => {
                if !unit(*threshold) {
                    return Err("repurposed_structures: threshold fuera de 0..1".into());
                }
                *input_block = resource_id(input_block)?;
                *output_block = resource_id(output_block)?;
            }
            Self::PieceChanceReplace {
                input_block,
                probability,
                ..
            } => {
                if !unit(*probability) {
                    return Err("repurposed_structures: probability fuera de 0..1".into());
                }
                *input_block = resource_id(input_block)?;
            }
            Self::RandomReplace {
                input_block,
                output_block,
                output_blocks,
                probability,
            } => {
                if !unit(*probability) {
                    return Err("repurposed_structures: probability fuera de 0..1".into());
                }
                *input_block = resource_id(input_block)?;
                if let Some(block) = output_block {
                    *block = resource_id(block)?;
                }
                ids(output_blocks)?;
            }
            Self::SpawnerRandomizing {
                rs_spawner_identifier,
                delay,
                max_nearby_entities,
                max_spawn_delay,
                min_spawn_delay,
                required_player_range,
                spawn_count,
                spawn_range,
                ..
            } => {
                if [
                    *delay,
                    *max_nearby_entities,
                    *max_spawn_delay,
                    *min_spawn_delay,
                    *required_player_range,
                    *spawn_count,
                    *spawn_range,
                ]
                .iter()
                .any(|value| *value < 0)
                {
                    return Err("repurposed_structures: valor de generador negativo".into());
                }
                *rs_spawner_identifier = resource_id(rs_spawner_identifier)?;
            }
            Self::SuperGravity {
                heightmap,
                ignore_block,
                ..
            } => {
                if !matches!(
                    heightmap.as_str(),
                    "WORLD_SURFACE_WG"
                        | "WORLD_SURFACE"
                        | "OCEAN_FLOOR_WG"
                        | "OCEAN_FLOOR"
                        | "MOTION_BLOCKING"
                        | "MOTION_BLOCKING_NO_LEAVES"
                ) {
                    return Err(format!("repurposed_structures: heightmap {heightmap}").into());
                }
                ids(ignore_block)?;
            }
            Self::CoralAliveDead {}
            | Self::EndGateway { .. }
            | Self::FillEndPortalFrame { .. }
            | Self::FloodWithWater { .. }
            | Self::ForcePlaceMushroomBlocks {}
            | Self::MineshaftSkyView {}
            | Self::RemoveFloatingBlocks {}
            | Self::StructureVoid {}
            | Self::ReplaceAirOnly { .. }
            | Self::ReplaceLiquidsOnly { .. }
            | Self::WaterlogWhenReplacingWater {}
            | Self::WallVinePost { .. }
            | Self::CeilingVinePost { .. } => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_the_mods_processors_at_any_depth() {
        let mut list = serde_json::json!({"processors": [
            {"processor_type": "minecraft:capped", "limit": 1,
             "delegate": {"processor_type": "repurposed_structures:structure_void_processor"}},
            {"processor_type": "repurposed_structures:post_process_list_processor",
             "delegates": [{"processor_type": "repurposed_structures:coral_alive_dead_processor"}]}
        ]});
        wrap(&mut list);
        assert_eq!(list["processors"][0]["delegate"]["processor_type"], WRAPPER);
        assert_eq!(list["processors"][1]["processor_type"], WRAPPER);
        assert_eq!(
            list["processors"][1]["rs"]["delegates"][0]["rs"]["processor_type"],
            "repurposed_structures:coral_alive_dead_processor"
        );
        let mut parsed: Vec<FabricProcessor> =
            serde_json::from_value(list["processors"].clone()).unwrap();
        for processor in &mut parsed {
            processor.validate().unwrap();
        }
    }
}

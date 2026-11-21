use serde::{Deserialize, Serialize};

use super::{density::resource_id, fabric::VerticalAnchor};
use crate::Result;

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum FabricStructure {
    #[serde(rename = "minecraft:jigsaw")]
    Jigsaw(JigsawStructure),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JigsawStructure {
    pub biomes: BiomeSelection,
    pub step: DecorationStep,
    #[serde(default)]
    pub terrain_adaptation: TerrainAdaptation,
    #[serde(default, rename = "spawn_overrides")]
    _spawn_overrides: Empty,
    pub start_pool: String,
    pub start_jigsaw_name: Option<String>,
    pub size: i32,
    pub start_height: StartHeight,
    pub project_start_to_heightmap: Option<SurfaceHeightmap>,
    pub dimension_padding: Option<i32>,
    pub max_distance_from_center: i32,
    pub use_expansion_hack: bool,
    pub liquid_settings: Option<LiquidSettings>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiquidSettings {
    ApplyWaterlogging,
    IgnoreWaterlogging,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecorationStep {
    RawGeneration,
    Lakes,
    LocalModifications,
    UndergroundStructures,
    SurfaceStructures,
    Strongholds,
    UndergroundOres,
    UndergroundDecoration,
    FluidSprings,
    VegetalDecoration,
    TopLayerModification,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
pub enum BiomeSelection {
    Id(String),
    List(Vec<String>),
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerrainAdaptation {
    #[default]
    None,
    BeardThin,
    BeardBox,
    Bury,
    Encapsulate,
}

#[derive(Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SurfaceHeightmap {
    WorldSurface,
    WorldSurfaceWg,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub enum StartHeight {
    Provider(HeightProvider),
    Anchor(VerticalAnchor),
}

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum HeightProvider {
    #[serde(rename = "minecraft:constant")]
    Constant { value: VerticalAnchor },
    #[serde(rename = "minecraft:uniform")]
    Uniform {
        min_inclusive: VerticalAnchor,
        max_inclusive: VerticalAnchor,
    },
}

impl FabricStructure {
    pub(super) fn validate(&mut self) -> Result<()> {
        let Self::Jigsaw(structure) = self;
        if !(0..=20).contains(&structure.size) {
            return Err("jigsaw: size fuera de 0..=20".into());
        }
        let max_distance = if matches!(structure.terrain_adaptation, TerrainAdaptation::None) {
            128
        } else {
            116
        };
        if !(1..=max_distance).contains(&structure.max_distance_from_center)
            || structure
                .dimension_padding
                .is_some_and(|value| !(0..=2032).contains(&value))
        {
            return Err(
                "jigsaw: max_distance_from_center o dimension_padding fuera de rango".into(),
            );
        }
        structure.start_pool = resource_id(&structure.start_pool)?;
        if let Some(name) = &mut structure.start_jigsaw_name {
            *name = resource_id(name)?;
        }
        match &mut structure.biomes {
            BiomeSelection::Id(id) => {
                *id = match id.strip_prefix('#') {
                    Some(tag) => format!("#{}", resource_id(tag)?),
                    None => resource_id(id)?,
                };
            }
            BiomeSelection::List(ids) => {
                for id in ids {
                    *id = resource_id(id)?;
                }
            }
        }
        match &structure.start_height {
            StartHeight::Anchor(value)
            | StartHeight::Provider(HeightProvider::Constant { value }) => value.validate(),
            StartHeight::Provider(HeightProvider::Uniform {
                min_inclusive,
                max_inclusive,
            }) => {
                min_inclusive.validate()?;
                max_inclusive.validate()
            }
        }
    }

    pub fn start_pool(&self) -> &str {
        let Self::Jigsaw(structure) = self;
        &structure.start_pool
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_jigsaw_structures_in_raw_generation() {
        let mut definition: FabricStructure = serde_json::from_str(
            r##"{"type":"minecraft:jigsaw","biomes":"#example:allowed","step":"raw_generation",
                "start_pool":"minecraft:empty","start_height":{"absolute":0},"size":1,
                "max_distance_from_center":128,"use_expansion_hack":false}"##,
        )
        .unwrap();
        definition.validate().unwrap();
        let FabricStructure::Jigsaw(structure) = definition;
        assert!(matches!(structure.step, DecorationStep::RawGeneration));
    }

    #[test]
    fn reads_a_structure_height_relative_to_sea_level() {
        let height: StartHeight = serde_json::from_str(r#"{"relative_to_sea_level":-5}"#).unwrap();
        let StartHeight::Anchor(anchor) = height else {
            panic!("expected a constant height anchor");
        };
        anchor.validate().unwrap();
        let anchor = pumpkin_util::y_offset::YOffset::from(anchor);
        assert_eq!(anchor.resolve_y(0, 128, 22), 17);
        assert_eq!(anchor.resolve_y(0, 128, 80), 75);
    }
}

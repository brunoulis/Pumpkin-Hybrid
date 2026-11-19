use crate::{Result, checksum::digest};
use pumpkin_util::{math::float_provider::FloatProvider, y_offset::YOffset};
use serde::Deserialize;
use serde_json::Value;
use std::num::NonZeroU32;

pub struct FabricCarver {
    pub canyon: Canyon,
    pub fingerprint: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Canyon {
    #[serde(rename = "type")]
    _kind: Kind,
    // Minecraft 26.3 reads aquifer settings from the noise generator.
    #[serde(rename = "aquifers_enabled", default)]
    _legacy_aquifers_enabled: Option<bool>,
    pub probability: f32,
    pub y: CarverHeight,
    pub vertical_rotation: FloatProvider,
    pub shape: CanyonShape,
}

#[derive(Deserialize)]
enum Kind {
    #[serde(rename = "minecraft:canyon", alias = "canyon")]
    Canyon,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CanyonShape {
    pub distance_factor: FloatProvider,
    pub thickness: FloatProvider,
    pub width_smoothness: i32,
    pub horizontal_radius_factor: FloatProvider,
    pub vertical_radius_default_factor: f32,
    pub vertical_radius_center_factor: f32,
    pub y_scale: FloatProvider,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub enum CarverHeight {
    Provider(HeightDistribution),
    Constant(YOffset),
}

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum HeightDistribution {
    #[serde(rename = "minecraft:uniform", alias = "uniform")]
    Uniform {
        min_inclusive: YOffset,
        max_inclusive: YOffset,
    },
    #[serde(rename = "minecraft:trapezoid", alias = "trapezoid")]
    Trapezoid {
        min_inclusive: YOffset,
        max_inclusive: YOffset,
        #[serde(default)]
        plateau: u16,
    },
    #[serde(rename = "minecraft:biased_to_bottom", alias = "biased_to_bottom")]
    BiasedToBottom {
        min_inclusive: YOffset,
        max_inclusive: YOffset,
        #[serde(default = "one")]
        inner: NonZeroU32,
    },
}

const fn one() -> NonZeroU32 {
    NonZeroU32::MIN
}

pub enum BuiltinCarver {
    Cave,
    CaveExtraUnderground,
    Canyon,
    NetherCave,
}

impl BuiltinCarver {
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "minecraft:cave" => Some(Self::Cave),
            "minecraft:cave_extra_underground" => Some(Self::CaveExtraUnderground),
            "minecraft:canyon" => Some(Self::Canyon),
            "minecraft:nether_cave" => Some(Self::NetherCave),
            _ => None,
        }
    }
}

impl FabricCarver {
    pub(super) fn parse(definition: Value) -> Result<Self> {
        let canyon: Canyon = serde_json::from_value(definition.clone())?;
        if !(0.0..=1.0).contains(&canyon.probability) {
            return Err("probability debe estar entre 0 y 1".into());
        }
        if canyon.shape.width_smoothness <= 0 {
            return Err("shape.width_smoothness debe ser positivo".into());
        }
        let valid_anchor = |offset: &YOffset| match offset {
            YOffset::Absolute(value) => (-2032..=2031).contains(&value.absolute),
            YOffset::AboveBottom(_) | YOffset::BelowTop(_) => true,
            YOffset::RelativeToSeaLevel(_) => false,
        };
        let (minimum, maximum) = match &canyon.y {
            CarverHeight::Constant(anchor) => (anchor, anchor),
            CarverHeight::Provider(distribution) => match distribution {
                HeightDistribution::BiasedToBottom { inner, .. }
                    if inner.get() > i32::MAX as u32 =>
                {
                    return Err("y.inner excede el rango de un entero de Java".into());
                }
                HeightDistribution::Uniform {
                    min_inclusive,
                    max_inclusive,
                }
                | HeightDistribution::Trapezoid {
                    min_inclusive,
                    max_inclusive,
                    ..
                }
                | HeightDistribution::BiasedToBottom {
                    min_inclusive,
                    max_inclusive,
                    ..
                } => (min_inclusive, max_inclusive),
            },
        };
        if !valid_anchor(minimum) || !valid_anchor(maximum) {
            return Err("y: ancla de altura fuera del contrato".into());
        }
        for (name, provider, source) in [
            (
                "vertical_rotation",
                &canyon.vertical_rotation,
                &definition["vertical_rotation"],
            ),
            (
                "shape.y_scale",
                &canyon.shape.y_scale,
                &definition["shape"]["y_scale"],
            ),
            (
                "shape.distance_factor",
                &canyon.shape.distance_factor,
                &definition["shape"]["distance_factor"],
            ),
            (
                "shape.thickness",
                &canyon.shape.thickness,
                &definition["shape"]["thickness"],
            ),
            (
                "shape.horizontal_radius_factor",
                &canyon.shape.horizontal_radius_factor,
                &definition["shape"]["horizontal_radius_factor"],
            ),
        ] {
            let min = provider.get_min();
            let max = provider.get_max();
            let bound = match name {
                "vertical_rotation" => f32::MAX,
                "shape.distance_factor" => 16.0,
                _ => 128.0,
            };
            if !(-bound..=bound).contains(&min)
                || !(-bound..=bound).contains(&max)
                || min > max
                || !(max - min).is_finite()
            {
                return Err(format!("{name}: rango inválido").into());
            }
            if source["plateau"]
                .as_f64()
                .is_some_and(|value| !(0.0..=f64::from(max - min)).contains(&value))
            {
                return Err(format!("{name}: plateau fuera del rango").into());
            }
        }
        // Bound the radii before the engine converts canyon coordinates to integers.
        for (name, radius) in [
            (
                "shape.vertical_radius_default_factor",
                canyon.shape.vertical_radius_default_factor,
            ),
            (
                "shape.vertical_radius_center_factor",
                canyon.shape.vertical_radius_center_factor,
            ),
        ] {
            if !(-128.0..=128.0).contains(&radius) {
                return Err(format!("{name}: rango inválido").into());
            }
        }
        Ok(Self {
            canyon,
            fingerprint: digest(serde_json::to_vec(&definition)?.as_slice())?,
        })
    }
}

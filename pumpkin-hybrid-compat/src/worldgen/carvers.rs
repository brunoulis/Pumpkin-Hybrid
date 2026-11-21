use crate::{Result, checksum::digest};
use pumpkin_util::{
    math::{float_provider::FloatProvider, int_provider::IntProvider},
    y_offset::YOffset,
};
use serde::Deserialize;
use serde_json::Value;
use std::{num::NonZeroU32, ops::RangeInclusive};

pub struct FabricCarver {
    pub probability: f32,
    pub y: CarverHeight,
    pub kind: CarverKind,
    pub fingerprint: String,
}

#[derive(Deserialize)]
struct Definition {
    // Minecraft 26.3 reads aquifer settings from the noise generator.
    #[serde(rename = "aquifers_enabled", default)]
    _legacy_aquifers_enabled: Option<bool>,
    probability: f32,
    y: CarverHeight,
    #[serde(flatten)]
    kind: CarverKind,
}

#[derive(Deserialize)]
#[serde(tag = "type")]
pub enum CarverKind {
    #[serde(rename = "minecraft:canyon", alias = "canyon")]
    Canyon(Canyon),
    #[serde(rename = "minecraft:cave", alias = "cave")]
    Cave(Cave),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Canyon {
    pub vertical_rotation: FloatProvider,
    pub shape: CanyonShape,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cave {
    #[serde(deserialize_with = "super::features::deserialize_int_provider")]
    pub count: IntProvider,
    pub horizontal_radius_multiplier: FloatProvider,
    pub vertical_radius_multiplier: FloatProvider,
    pub floor_level: FloatProvider,
    pub room_vertical_radius_multiplier: FloatProvider,
    #[serde(default = "unit_radius")]
    pub start_vertical_radius_multiplier: FloatProvider,
    pub thickness: FloatProvider,
    #[serde(default)]
    pub weird_thickness_bias: bool,
}

fn unit_radius() -> FloatProvider {
    FloatProvider::Constant(1.0)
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
        let carver: Definition = serde_json::from_value(definition.clone())?;
        if !(0.0..=1.0).contains(&carver.probability) {
            return Err("probability debe estar entre 0 y 1".into());
        }
        let valid_anchor = |offset: &YOffset| match offset {
            YOffset::Absolute(value) => (-2032..=2031).contains(&value.absolute),
            YOffset::AboveBottom(_) | YOffset::BelowTop(_) => true,
            YOffset::RelativeToSeaLevel(_) => false,
        };
        let (minimum, maximum) = match &carver.y {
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
        match &carver.kind {
            CarverKind::Canyon(canyon) => canyon.validate(&definition)?,
            CarverKind::Cave(cave) => cave.validate(&definition)?,
        }
        Ok(Self {
            probability: carver.probability,
            y: carver.y,
            kind: carver.kind,
            fingerprint: digest(serde_json::to_vec(&definition)?.as_slice())?,
        })
    }
}

impl Canyon {
    fn validate(&self, definition: &Value) -> Result<()> {
        if self.shape.width_smoothness <= 0 {
            return Err("shape.width_smoothness debe ser positivo".into());
        }
        validate_float(
            "vertical_rotation",
            &self.vertical_rotation,
            &definition["vertical_rotation"],
            -f32::MAX..=f32::MAX,
        )?;
        for (name, provider, bound) in [
            ("y_scale", &self.shape.y_scale, 128.0),
            ("distance_factor", &self.shape.distance_factor, 16.0),
            ("thickness", &self.shape.thickness, 128.0),
            (
                "horizontal_radius_factor",
                &self.shape.horizontal_radius_factor,
                128.0,
            ),
        ] {
            validate_float(
                &format!("shape.{name}"),
                provider,
                &definition["shape"][name],
                -bound..=bound,
            )?;
        }
        // Bound the radii before the engine converts canyon coordinates to integers.
        for (name, radius) in [
            (
                "shape.vertical_radius_default_factor",
                self.shape.vertical_radius_default_factor,
            ),
            (
                "shape.vertical_radius_center_factor",
                self.shape.vertical_radius_center_factor,
            ),
        ] {
            if !(-128.0..=128.0).contains(&radius) {
                return Err(format!("{name}: rango inválido").into());
            }
        }
        Ok(())
    }
}

impl Cave {
    fn validate(&self, definition: &Value) -> Result<()> {
        super::features::bounds(&self.count, "count", 0, i32::MAX)?;
        for (name, provider, bounds) in [
            (
                "horizontal_radius_multiplier",
                &self.horizontal_radius_multiplier,
                -128.0..=128.0,
            ),
            (
                "vertical_radius_multiplier",
                &self.vertical_radius_multiplier,
                -128.0..=128.0,
            ),
            (
                "room_vertical_radius_multiplier",
                &self.room_vertical_radius_multiplier,
                -128.0..=128.0,
            ),
            (
                "start_vertical_radius_multiplier",
                &self.start_vertical_radius_multiplier,
                -128.0..=128.0,
            ),
            ("floor_level", &self.floor_level, -1.0..=1.0),
            ("thickness", &self.thickness, 0.0..=128.0),
        ] {
            validate_float(name, provider, &definition[name], bounds)?;
        }
        Ok(())
    }
}

fn validate_float(
    name: &str,
    provider: &FloatProvider,
    source: &Value,
    bounds: RangeInclusive<f32>,
) -> Result<()> {
    let min = provider.get_min();
    let max = provider.get_max();
    if !bounds.contains(&min) || !bounds.contains(&max) || min > max || !(max - min).is_finite() {
        return Err(format!("{name}: rango inválido").into());
    }
    if source["plateau"]
        .as_f64()
        .is_some_and(|value| !(0.0..=f64::from(max - min)).contains(&value))
    {
        return Err(format!("{name}: plateau fuera del rango").into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn accepts_a_cave_with_a_very_biased_count_and_rejects_negative_counts() {
        let mut json = json!({
            "type": "minecraft:cave",
            "probability": 0.25,
            "y": {"absolute": 35},
            "count": {"type": "minecraft:very_biased_to_bottom", "min_inclusive": 0, "max_inclusive": 20},
            "floor_level": -0.7,
            "horizontal_radius_multiplier": 1,
            "vertical_radius_multiplier": 0.8,
            "room_vertical_radius_multiplier": 0.5,
            "thickness": {"type": "minecraft:trapezoid", "min": 0, "max": 5, "plateau": 1},
            "weird_thickness_bias": true
        });
        let carver = FabricCarver::parse(json.clone()).unwrap();
        let CarverKind::Cave(cave) = carver.kind else {
            panic!("expected a cave carver");
        };
        assert_eq!(cave.count.get_max(), 20);
        assert_eq!(
            cave.start_vertical_radius_multiplier,
            FloatProvider::Constant(1.0)
        );
        json["count"]["min_inclusive"] = json!(-1);
        let error = FabricCarver::parse(json).err().unwrap();
        assert!(error.to_string().contains("count:"));
    }
}

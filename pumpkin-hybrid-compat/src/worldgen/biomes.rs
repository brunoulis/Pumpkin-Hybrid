use crate::Result;
use serde::Deserialize;
use serde_json::{Map, Value};

pub struct FabricBiome {
    pub name: String,
    pub definition: Value,
    pub weather: BiomeWeather,
    pub features: Vec<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Definition {
    #[serde(flatten)]
    weather: BiomeWeather,
    #[serde(default)]
    attributes: Map<String, Value>,
    effects: Map<String, Value>,
    carvers: Vec<Value>,
    features: Vec<Vec<String>>,
}

#[derive(Deserialize)]
pub struct BiomeWeather {
    pub has_precipitation: bool,
    pub temperature: f32,
    pub downfall: f32,
    pub temperature_modifier: Option<TemperatureModifier>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemperatureModifier {
    None,
    Frozen,
}

fn is_color(value: &Value) -> bool {
    value.as_u64().is_some_and(|color| color <= 0xff_ffff)
        || value.as_str().is_some_and(|color| {
            color.len() == 7
                && color.starts_with('#')
                && color[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
        })
}

impl FabricBiome {
    pub(super) fn parse(name: String, definition: Value) -> Result<Self> {
        let decoded: Definition = serde_json::from_value(definition.clone())?;
        if !decoded.weather.temperature.is_finite()
            || !decoded.weather.downfall.is_finite()
            || !decoded.carvers.is_empty()
            || decoded.features.len() > 11
        {
            return Err("bioma fuera del contrato de clima, carvers y features".into());
        }
        if !decoded.effects.contains_key("water_color") {
            return Err("el bioma requiere effects.water_color".into());
        }
        for (key, value) in &decoded.effects {
            if !matches!(
                key.as_str(),
                "water_color" | "grass_color" | "foliage_color" | "dry_foliage_color"
            ) || !is_color(value)
            {
                return Err(format!("effects.{key} fuera del contrato de colores").into());
            }
        }
        for (key, value) in &decoded.attributes {
            if !matches!(
                key.as_str(),
                "minecraft:visual/sky_color"
                    | "minecraft:visual/fog_color"
                    | "minecraft:visual/water_fog_color"
            ) || !is_color(value)
            {
                return Err(format!("attributes.{key} fuera del contrato de colores").into());
            }
        }
        Ok(Self {
            name,
            definition,
            weather: decoded.weather,
            features: decoded.features,
        })
    }
}

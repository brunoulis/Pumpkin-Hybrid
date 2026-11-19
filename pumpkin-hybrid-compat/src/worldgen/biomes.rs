use crate::Result;
use serde::Deserialize;
use serde_json::{Map, Value};

use super::ambient::AmbientReferences;
use super::spawns::MobSpawns;
use super::tags::valid_resource_id;

pub struct FabricBiome {
    pub name: String,
    pub definition: Value,
    pub weather: BiomeWeather,
    pub features: Vec<Vec<String>>,
    pub carvers: Vec<String>,
    pub ambient: AmbientReferences,
    pub mob_spawns: Option<MobSpawns>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Definition {
    #[serde(flatten)]
    weather: BiomeWeather,
    #[serde(default)]
    attributes: Map<String, Value>,
    effects: Map<String, Value>,
    carvers: CarverList,
    features: Vec<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum CarverList {
    Many(Vec<String>),
    One(String),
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
            || decoded.features.len() > 11
        {
            return Err("bioma fuera del contrato de clima y features".into());
        }
        let mut carvers = match decoded.carvers {
            CarverList::One(id) => vec![id],
            CarverList::Many(ids) => ids,
        };
        for id in &mut carvers {
            if !valid_resource_id(id) {
                return Err(format!("carvers: identificador {id:?} fuera del contrato").into());
            }
            if !id.contains(':') {
                *id = format!("minecraft:{id}");
            }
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
        let mut ambient = AmbientReferences::default();
        let mut mob_spawns = None;
        for (key, value) in decoded.attributes {
            match key.as_str() {
                "minecraft:visual/sky_color"
                | "minecraft:visual/fog_color"
                | "minecraft:visual/water_fog_color"
                    if is_color(&value) =>
                {
                    Ok(())
                }
                "minecraft:audio/ambient_sounds" => ambient.register_sounds(value),
                "minecraft:visual/ambient_particles" => ambient.register_particles(value),
                "minecraft:gameplay/natural_mob_spawns" => {
                    MobSpawns::parse(value).map(|rules| mob_spawns = Some(rules))
                }
                _ => Err("fuera del contrato de atributos de bioma".into()),
            }
            .map_err(|error| format!("attributes.{key}: {error}"))?;
        }
        Ok(Self {
            name,
            definition,
            weather: decoded.weather,
            features: decoded.features,
            carvers,
            ambient,
            mob_spawns,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_weighted_natural_spawns_and_rejects_invalid_groups() {
        let mut definition = json!({
            "temperature": 0.5, "downfall": 0.5, "has_precipitation": false,
            "effects": {"water_color": 9995221}, "features": [], "carvers": [],
            "attributes": {
                "minecraft:gameplay/natural_mob_spawns": {
                    "modifier": "overlay",
                    "argument": {
                        "spawns_by_category": {"monster": [
                            {"type":"minecraft:phantom","weight":5,"count":1},
                            {"type":"minecraft:enderman","weight":10,"count":{"type":"minecraft:uniform","min_inclusive":2,"max_inclusive":4}}
                        ]},
                        "spawn_costs":{"phantom":{"energy_budget":0.12,"charge":1}}
                    }
                }
            },
        });
        let biome = FabricBiome::parse("example:cliffs".into(), definition.clone()).unwrap();
        assert_eq!(biome.definition, definition);
        definition["attributes"]["minecraft:gameplay/natural_mob_spawns"]["argument"]["spawns_by_category"]
            ["monster"][1]["count"]["min_inclusive"] = json!(5);
        let error = FabricBiome::parse("example:cliffs".into(), definition)
            .err()
            .unwrap();
        assert!(error.to_string().contains("min_inclusive"));
    }

    #[test]
    fn preserves_client_ambient_attributes_and_checks_their_shape() {
        let definition = json!({
            "temperature": 0.5, "downfall": 0.5, "has_precipitation": false,
            "effects": {"water_color": 9995221}, "features": [], "carvers": [],
            "attributes": {
                "minecraft:audio/ambient_sounds": {
                    "loop": "minecraft:ambient.warped_forest.loop",
                    "mood": {"sound":"minecraft:ambient.cave","tick_delay":6000,"block_search_extent":8,"offset":2},
                    "additions": {"sound":"minecraft:block.amethyst_block.chime","tick_chance":0.004}
                },
                "minecraft:visual/ambient_particles": {
                    "modifier": "append",
                    "argument": [{"particle":{"type":"minecraft:ash"},"probability":0.08}]
                }
            },
        });
        let biome = FabricBiome::parse("example:basin".into(), definition.clone()).unwrap();
        assert_eq!(biome.definition, definition);
        assert_eq!(biome.ambient.particles, ["minecraft:ash"]);
        assert_eq!(
            biome.ambient.sounds,
            [
                "minecraft:ambient.cave",
                "minecraft:ambient.warped_forest.loop",
                "minecraft:block.amethyst_block.chime",
            ],
        );

        let mut null_sound = definition.clone();
        null_sound["attributes"]["minecraft:audio/ambient_sounds"]["loop"] = Value::Null;
        let error = FabricBiome::parse("example:basin".into(), null_sound)
            .err()
            .unwrap();
        assert!(error.to_string().contains("minecraft:audio/ambient_sounds"));

        let mut malformed = definition;
        malformed["attributes"]["minecraft:visual/ambient_particles"]["argument"][0]["probability"] =
            json!(1.2);
        let error = FabricBiome::parse("example:basin".into(), malformed)
            .err()
            .unwrap();
        assert!(
            error
                .to_string()
                .contains("minecraft:visual/ambient_particles")
        );
    }
}

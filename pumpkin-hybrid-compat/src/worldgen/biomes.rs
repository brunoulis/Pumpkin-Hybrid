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
    pub bed_rule: Option<super::DimensionBedRule>,
    pub respawn_anchor_works: Option<bool>,
    /// `increased_fire_burnout`, `snow_golem_melts` and `can_pillager_patrol_spawn`.
    pub boolean_attributes: Vec<(String, bool)>,
    pub creature_spawn_probability: Option<f32>,
    pub sun_angle: Option<f32>,
    pub moon_angle: Option<f32>,
    pub moon_phase: Option<String>,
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
    // Java 26.3 ignores these legacy fields when decoding a biome.
    #[serde(rename = "spawners")]
    _legacy_spawners: Option<serde::de::IgnoredAny>,
    #[serde(rename = "spawn_costs")]
    _legacy_spawn_costs: Option<serde::de::IgnoredAny>,
    #[serde(rename = "values")]
    _legacy_values: Option<serde::de::IgnoredAny>,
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
    value.as_u64().is_some_and(|color| color <= 0xff_ffff) || is_hex_color(value, 6)
}

fn is_hex_color(value: &Value, digits: usize) -> bool {
    value
        .as_str()
        .and_then(|color| color.strip_prefix('#'))
        .is_some_and(|hex| hex.len() == digits && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

fn override_value(value: &Value) -> Option<&Value> {
    match value.as_object() {
        Some(layer)
            if layer.len() == 2
                && layer.get("modifier").and_then(Value::as_str) == Some("override") =>
        {
            layer.get("argument")
        }
        Some(_) => None,
        None => Some(value),
    }
}

/// A float the client evaluates: a number, or a vanilla float modifier over the dimension's value.
fn client_float(value: &Value) -> bool {
    let finite = |value: &Value| value.as_f64().is_some_and(f64::is_finite);
    match value.as_object() {
        Some(layer) => {
            layer.len() == 2
                && matches!(
                    layer.get("modifier").and_then(Value::as_str),
                    Some("override" | "add" | "subtract" | "multiply" | "minimum" | "maximum")
                )
                && layer.get("argument").is_some_and(finite)
        }
        None => finite(value),
    }
}

fn float_attribute(value: &Value) -> Option<f32> {
    let number = override_value(value)?.as_f64()? as f32;
    number.is_finite().then_some(number)
}

impl FabricBiome {
    /// The definition the client receives. Like vanilla's biome network codec, it keeps only
    /// synced attributes; the rest can name server-only content such as mod entity types.
    pub fn network_definition(&self) -> Value {
        const SYNCED_GAMEPLAY: [&str; 5] = [
            "minecraft:gameplay/sky_light_level",
            "minecraft:gameplay/water_evaporates",
            "minecraft:gameplay/fast_lava",
            "minecraft:gameplay/piglins_zombify",
            "minecraft:gameplay/creaking_active",
        ];
        let mut definition = self.definition.clone();
        if let Some(attributes) = definition
            .get_mut("attributes")
            .and_then(Value::as_object_mut)
        {
            attributes.retain(|key, _| {
                !key.starts_with("minecraft:gameplay/") || SYNCED_GAMEPLAY.contains(&key.as_str())
            });
        }
        definition
    }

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
            // `BiomeSpecialEffects.GrassColorModifier`: the client tints grass by it.
            if key == "grass_color_modifier"
                && matches!(value.as_str(), Some("none" | "dark_forest" | "swamp"))
            {
                continue;
            }
            // `BiomeSpecialEffects.CODEC` of 26.3 reads only these colors and ignores the rest,
            // such as the `sky_color` and `fog_color` that moved to the attributes.
            if !matches!(
                key.as_str(),
                "water_color" | "grass_color" | "foliage_color" | "dry_foliage_color"
            ) {
                continue;
            }
            if !is_color(value) {
                return Err(format!("effects.{key} fuera del contrato de colores").into());
            }
        }
        let mut ambient = AmbientReferences::default();
        let mut mob_spawns = None;
        let mut bed_rule = None;
        let mut respawn_anchor_works = None;
        let mut boolean_attributes = Vec::new();
        let mut creature_spawn_probability = None;
        let mut sun_angle = None;
        let mut moon_angle = None;
        let mut moon_phase = None;
        let unsupported = || "fuera del contrato de atributos de bioma".into();
        for (key, value) in decoded.attributes {
            match key.as_str() {
                "minecraft:visual/sky_color"
                | "minecraft:visual/fog_color"
                | "minecraft:visual/water_fog_color"
                | "minecraft:visual/block_light_tint"
                | "minecraft:visual/ambient_light_color"
                    if is_color(&value) =>
                {
                    Ok(())
                }
                "minecraft:visual/cloud_color" if is_hex_color(&value, 8) => Ok(()),
                "minecraft:visual/cloud_height"
                | "minecraft:visual/fog_start_distance"
                | "minecraft:visual/fog_end_distance"
                | "minecraft:visual/water_fog_start_distance"
                | "minecraft:visual/water_fog_end_distance"
                | "minecraft:visual/sky_light_factor"
                | "minecraft:visual/star_brightness"
                    if client_float(&value) =>
                {
                    Ok(())
                }
                "minecraft:visual/sun_angle" => float_attribute(&value)
                    .map(|angle| sun_angle = Some(angle))
                    .ok_or_else(unsupported),
                "minecraft:visual/moon_angle" => float_attribute(&value)
                    .map(|angle| moon_angle = Some(angle))
                    .ok_or_else(unsupported),
                "minecraft:visual/moon_phase" => {
                    match override_value(&value).and_then(Value::as_str) {
                        Some(
                            phase @ ("full_moon" | "waning_gibbous" | "third_quarter"
                            | "waning_crescent" | "new_moon" | "waxing_crescent"
                            | "first_quarter" | "waxing_gibbous"),
                        ) => {
                            moon_phase = Some(phase.to_owned());
                            Ok(())
                        }
                        _ => Err(unsupported()),
                    }
                }
                "minecraft:audio/background_music" => ambient.register_music(value),
                "minecraft:audio/ambient_sounds" => ambient.register_sounds(value),
                "minecraft:visual/ambient_particles" => ambient.register_particles(value),
                "minecraft:gameplay/natural_mob_spawns" => {
                    MobSpawns::parse(value).map(|rules| mob_spawns = Some(rules))
                }
                "minecraft:gameplay/bed_rule" => serde_json::from_value(value)
                    .map(|rule| bed_rule = Some(rule))
                    .map_err(Into::into),
                "minecraft:gameplay/respawn_anchor_works" => serde_json::from_value(value)
                    .map(|works| respawn_anchor_works = Some(works))
                    .map_err(Into::into),
                "minecraft:gameplay/increased_fire_burnout"
                | "minecraft:gameplay/snow_golem_melts"
                | "minecraft:gameplay/can_pillager_patrol_spawn" => serde_json::from_value(value)
                    .map(|flag| boolean_attributes.push((key.clone(), flag)))
                    .map_err(Into::into),
                // Vanilla bounds it to `0..1` with `Codec.floatRange(0, 0.9999999)`.
                "minecraft:gameplay/creature_world_gen_spawn_probability" => {
                    float_attribute(&value)
                        .filter(|chance| (0.0..1.0).contains(chance))
                        .map(|chance| creature_spawn_probability = Some(chance))
                        .ok_or_else(unsupported)
                }
                "minecraft:audio/music_volume" if client_float(&value) => Ok(()),
                _ => Err(unsupported()),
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
            bed_rule,
            respawn_anchor_works,
            boolean_attributes,
            creature_spawn_probability,
            sun_angle,
            moon_angle,
            moon_phase,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_26_3_biome_attribute_forms() {
        let mut definition = json!({
            "temperature": 0.8, "downfall": 0.9, "has_precipitation": true,
            "attributes": {
                "minecraft:visual/water_fog_end_distance": {"modifier": "multiply", "argument": 0.85},
                "minecraft:audio/music_volume": 0.5,
                "minecraft:gameplay/increased_fire_burnout": true,
                "minecraft:gameplay/snow_golem_melts": true,
                "minecraft:gameplay/creature_world_gen_spawn_probability": 0.07
            },
        });
        definition["effects"] = json!({"water_color": "#617b64", "grass_color_modifier": "swamp"});
        definition["features"] = json!([]);
        definition["carvers"] = json!([]);
        let biome = FabricBiome::parse("quiz:swampy".to_owned(), definition.clone()).unwrap();
        assert_eq!(
            biome.boolean_attributes,
            [
                ("minecraft:gameplay/increased_fire_burnout".to_owned(), true),
                ("minecraft:gameplay/snow_golem_melts".to_owned(), true)
            ]
        );
        assert_eq!(biome.creature_spawn_probability, Some(0.07));
        definition["attributes"]["minecraft:visual/water_fog_end_distance"]["modifier"] =
            json!("alpha_blend");
        assert!(FabricBiome::parse("quiz:swampy".to_owned(), definition).is_err());
    }

    #[test]
    fn network_definition_keeps_only_synced_attributes() {
        let mut definition = json!({
            "temperature": 0.5, "downfall": 0.5, "has_precipitation": false,
            "attributes": {
                "minecraft:gameplay/natural_mob_spawns": {
                    "modifier": "overlay",
                    "argument": {"spawns_by_category": {"monster": [{"type":"minecraft:phantom","weight":5,"count":1}]}}
                },
                "minecraft:gameplay/respawn_anchor_works": true,
                "minecraft:visual/sky_color": "#123456"
            },
        });
        definition["effects"] = json!({"water_color": 9995221});
        definition["features"] = json!([]);
        definition["carvers"] = json!([]);
        let biome = FabricBiome::parse("quiz:spawny".to_owned(), definition).unwrap();
        assert_eq!(
            biome.network_definition()["attributes"],
            json!({"minecraft:visual/sky_color": "#123456"})
        );
        assert!(
            biome.definition["attributes"]["minecraft:gameplay/natural_mob_spawns"].is_object()
        );
    }

    #[test]
    fn legacy_biome_fields_do_not_register_natural_mob_spawns() {
        let definition = json!({
            "temperature": 0, "downfall": 0, "has_precipitation": false,
            "effects": {"water_color": 0}, "features": [], "carvers": [],
            "spawners": {"monster": [{"type": "example:hound", "weight": 4, "count": 1}]},
            "spawn_costs": {"example:hound": {"energy_budget": 0.64, "charge": 1}},
            "values": []
        });
        let biome = FabricBiome::parse("example:legacy".into(), definition.clone()).unwrap();
        assert!(biome.mob_spawns.is_none());
        assert_eq!(biome.definition, definition);
    }

    #[test]
    fn reads_biome_celestial_overrides() {
        let mut definition = json!({
            "temperature": 0.5, "downfall": 0.5, "has_precipitation": false,
            "effects": {"water_color": "#000000"}, "features": [], "carvers": [],
            "attributes": {
                "minecraft:visual/sun_angle": 180,
                "minecraft:visual/moon_angle": {"modifier": "override", "argument": 40},
                "minecraft:visual/moon_phase": "full_moon"
            }
        });
        let biome = FabricBiome::parse("example:dark".into(), definition.clone()).unwrap();
        assert_eq!(biome.sun_angle, Some(180.0));
        assert_eq!(biome.moon_angle, Some(40.0));
        assert_eq!(biome.moon_phase.as_deref(), Some("full_moon"));
        assert_eq!(biome.definition, definition);

        definition["attributes"]["minecraft:visual/moon_phase"] = json!("unknown_moon");
        let error = FabricBiome::parse("example:dark".into(), definition)
            .err()
            .unwrap();
        assert!(
            error
                .to_string()
                .contains("attributes.minecraft:visual/moon_phase")
        );
    }

    #[test]
    fn preserves_underwater_fog_and_other_visual_layers() {
        let mut definition = json!({
            "temperature": 0.5, "downfall": 0.5, "has_precipitation": false,
            "effects": {"water_color": "#000000"}, "features": [], "carvers": [],
            "attributes": {
                "minecraft:visual/water_fog_color": "#000000",
                "minecraft:visual/water_fog_start_distance": {"modifier": "override", "argument": 1.5},
                "minecraft:visual/water_fog_end_distance": 16,
                "minecraft:visual/sky_light_factor": 1,
                "minecraft:visual/star_brightness": 0.5,
                "minecraft:visual/block_light_tint": "#808080"
            }
        });
        let biome = FabricBiome::parse("example:hadal".into(), definition.clone())
            .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(biome.definition, definition);

        let end = "minecraft:visual/water_fog_end_distance";
        definition["attributes"][end] = json!("16");
        let error = FabricBiome::parse("example:hadal".into(), definition)
            .err()
            .unwrap();
        assert_eq!(
            error.to_string(),
            format!("attributes.{end}: fuera del contrato de atributos de bioma")
        );
    }

    #[test]
    fn reads_bed_and_respawn_anchor_rules_declared_by_a_biome() {
        let mut definition = json!({
            "temperature": 0, "downfall": 0, "has_precipitation": false,
            "effects": {"water_color": 4159204}, "features": [], "carvers": [],
            "attributes": {
                "minecraft:gameplay/bed_rule": {
                    "can_sleep": "always", "can_set_spawn": "never", "destroy_on_use": false
                },
                "minecraft:gameplay/respawn_anchor_works": true
            }
        });
        let biome = FabricBiome::parse("example:shelter".into(), definition.clone())
            .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(biome.definition, definition);
        assert!(matches!(
            biome.bed_rule.unwrap().can_set_spawn,
            super::super::BedRuleChoice::Never
        ));
        assert_eq!(biome.respawn_anchor_works, Some(true));
        definition["attributes"]["minecraft:gameplay/respawn_anchor_works"] = json!("true");
        let error = FabricBiome::parse("example:shelter".into(), definition)
            .err()
            .unwrap();
        assert!(
            error
                .to_string()
                .contains("minecraft:gameplay/respawn_anchor_works")
        );
    }

    #[test]
    fn preserves_inline_sound_events_and_collects_their_assets() {
        let mut definition = json!({
            "temperature": 0.5, "downfall": 0.5, "has_precipitation": false,
            "effects": {"water_color": 9995221}, "features": [], "carvers": [],
            "attributes": {
                "minecraft:audio/ambient_sounds": {
                    "loop": {"sound_id": "example:hum", "range": 24.5},
                    "additions": {"sound": "minecraft:ambient.cave", "tick_chance": 0.04}
                },
                "minecraft:audio/background_music": {
                    "default": {"sound": {"sound_id": "example:music"}, "min_delay": 1, "max_delay": 20}
                }
            }
        });
        let biome = FabricBiome::parse("example:basin".into(), definition.clone())
            .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(biome.definition, definition);
        assert_eq!(biome.ambient.sounds, ["minecraft:ambient.cave"]);
        assert_eq!(
            biome.ambient.inline_sounds,
            ["example:hum", "example:music"]
        );
        definition["attributes"]["minecraft:audio/ambient_sounds"]["loop"]["sound_id"] =
            json!("invalid sound");
        assert!(FabricBiome::parse("example:basin".into(), definition).is_err());
    }

    #[test]
    fn preserves_music_and_visual_attributes_without_rewriting_the_biome() {
        let mut definition = json!({
            "temperature": 0.5, "downfall": 0.5, "has_precipitation": false,
            "effects": {"water_color": 9995221}, "features": [], "carvers": [],
            "attributes": {
                "minecraft:audio/background_music": {
                    "default": {"sound":"minecraft:music.overworld.cherry_grove","min_delay":12000,"max_delay":24000},
                    "underwater": {"sound":"minecraft:music.under_water","min_delay":0,"max_delay":20,"replace_current_music":true}
                },
                "minecraft:visual/ambient_light_color": "#54a68d",
                "minecraft:visual/cloud_color": "#ccffffff",
                "minecraft:visual/cloud_height": 232.33,
                "minecraft:visual/fog_start_distance": {"modifier":"override","argument":0},
                "minecraft:visual/fog_end_distance": {"modifier":"override","argument":200}
            },
        });
        let biome = FabricBiome::parse("example:basin".into(), definition.clone()).unwrap();
        assert_eq!(biome.definition, definition);
        assert_eq!(
            biome.ambient.sounds,
            [
                "minecraft:music.overworld.cherry_grove",
                "minecraft:music.under_water"
            ]
        );

        let music = "minecraft:audio/background_music";
        let mut invalid = definition.clone();
        invalid["attributes"][music]["default"]["min_delay"] = json!(24001);
        let error = FabricBiome::parse("example:basin".into(), invalid)
            .err()
            .unwrap();
        assert!(error.to_string().contains("min_delay"), "{error}");

        // Float attributes take vanilla's float modifiers; `alpha_blend` is for colors only.
        let fog = "minecraft:visual/fog_end_distance";
        definition["attributes"][fog]["modifier"] = json!("alpha_blend");
        let error = FabricBiome::parse("example:basin".into(), definition)
            .err()
            .unwrap();
        assert!(error.to_string().contains(fog), "{error}");
    }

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

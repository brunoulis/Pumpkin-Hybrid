use std::{collections::BTreeMap, path::PathBuf};

use pumpkin_data::{
    biome::{Biome, SpawnCosts, Spawner},
    biome_registry::{Registration, SpawnRoster, SpawnRules},
    entity::{EntityType, MobCategory},
    particle::Particle,
    placed_feature::PlacedFeature,
    sound::Sound,
};
use pumpkin_hybrid_compat::{
    Result,
    checksum::digest,
    worldgen::{FabricBiome, MobSpawns, SpawnCategory, TemperatureModifier},
};
use pumpkin_util::biome::{TemperatureModifier as EngineModifier, Weather};
use pumpkin_world::generation::feature::placed_features::PLACED_FEATURES;

fn prepare_spawns(data: MobSpawns) -> Result<SpawnRules> {
    let entity_type = |id: &str| {
        EntityType::from_name(id.strip_prefix("minecraft:").unwrap_or(id))
            .filter(|kind| kind.mob && kind.summonable && kind.category != &MobCategory::MISC)
            .ok_or_else(|| format!("entidad {id} fuera del contrato de aparición de criaturas"))
    };
    let mut rules = SpawnRules::default();
    for (category, mobs) in data.spawns_by_category {
        let category = match category {
            SpawnCategory::Monster => MobCategory::MONSTER,
            SpawnCategory::Creature => MobCategory::CREATURE,
            SpawnCategory::Ambient => MobCategory::AMBIENT,
            SpawnCategory::Axolotls => MobCategory::AXOLOTLS,
            SpawnCategory::UndergroundWaterCreature => MobCategory::UNDERGROUND_WATER_CREATURE,
            SpawnCategory::WaterCreature => MobCategory::WATER_CREATURE,
            SpawnCategory::WaterAmbient => MobCategory::WATER_AMBIENT,
            SpawnCategory::Misc => MobCategory::MISC,
        };
        let entries = mobs
            .into_iter()
            .map(|mob| {
                let kind = entity_type(&mob.entity)?;
                let (min_count, max_count) = mob.count_bounds();
                Ok((
                    mob.weight,
                    Spawner {
                        r#type: kind.resource_name,
                        min_count,
                        max_count,
                    },
                ))
            })
            .collect::<std::result::Result<Vec<_>, String>>()?;
        rules.categories[category.id] = Some(SpawnRoster::new(entries)?);
    }
    for (id, cost) in data.spawn_costs {
        let entity = entity_type(&id)?;
        if rules
            .costs
            .insert(
                entity.resource_name,
                SpawnCosts {
                    energy_budget: cost.energy_budget,
                    charge: cost.charge,
                },
            )
            .is_some()
        {
            return Err(format!("coste duplicado para la entidad {id}").into());
        }
    }
    Ok(rules)
}

pub(super) fn install(jars: Vec<(PathBuf, Vec<FabricBiome>)>) -> Result<BTreeMap<String, String>> {
    let mut saved = BTreeMap::new();
    let mut registrations = Vec::new();
    for (jar, biomes) in jars {
        for biome in biomes {
            if let Some(name) = biome.name.strip_prefix("minecraft:")
                && Biome::from_name(name).is_none()
            {
                return Err(format!(
                    "{}: bioma vanilla {} desconocido",
                    jar.display(),
                    biome.name
                )
                .into());
            }
            if let Some(sound) = biome.ambient.sounds.iter().find(|sound| {
                Sound::from_name(sound.strip_prefix("minecraft:").unwrap_or(sound)).is_none()
            }) {
                return Err(format!(
                    "{}: bioma {} requiere el sonido {sound}",
                    jar.display(),
                    biome.name
                )
                .into());
            }
            for particle in &biome.ambient.particles {
                use Particle::*;
                let name = particle.strip_prefix("minecraft:").unwrap_or(particle);
                if matches!(
                    Particle::from_name(name),
                    None | Some(
                        Block
                            | BlockMarker
                            | BlockCrumble
                            | DragonBreath
                            | Dust
                            | DustColorTransition
                            | DustPillar
                            | Effect
                            | EntityEffect
                            | FallingDust
                            | Flash
                            | Geyser
                            | GeyserBase
                            | GeyserPlume
                            | GeyserPoof
                            | InstantEffect
                            | Item
                            | SculkCharge
                            | Shriek
                            | TintedLeaves
                            | Trail
                            | Vibration
                    )
                ) {
                    return Err(format!(
                        "{}: bioma {} requiere la partícula simple {particle}",
                        jar.display(),
                        biome.name
                    )
                    .into());
                }
            }
            let fingerprint = digest(serde_json::to_vec(&biome.definition)?.as_slice())?;
            if saved.insert(biome.name.clone(), fingerprint).is_some() {
                return Err(format!("{}: bioma {} duplicado", jar.display(), biome.name).into());
            }
            let features = biome
                .features
                .into_iter()
                .map(|step| {
                    step.into_iter()
                        .map(|id| {
                            PlacedFeature::from_name(id.strip_prefix("minecraft:").unwrap_or(&id))
                                .filter(|key| PLACED_FEATURES.contains_key(key))
                                .ok_or_else(|| {
                                    format!(
                                        "{}: bioma {} requiere el placed_feature {id}",
                                        jar.display(),
                                        biome.name,
                                    )
                                })
                        })
                        .collect::<std::result::Result<Vec<_>, _>>()
                })
                .collect::<std::result::Result<Vec<_>, _>>()?;
            let weather = biome.weather;
            let spawn_rules = biome
                .mob_spawns
                .map(prepare_spawns)
                .transpose()
                .map_err(|error| format!("{}: bioma {}: {error}", jar.display(), biome.name))?;
            registrations.push(Registration {
                name: biome.name,
                weather: Weather::new(
                    weather.has_precipitation,
                    weather.temperature,
                    match weather.temperature_modifier {
                        Some(TemperatureModifier::Frozen) => EngineModifier::Frozen,
                        _ => EngineModifier::None,
                    },
                    weather.downfall,
                ),
                features,
                spawn_rules,
                network_data: pumpkin_core::data::datapack::dynamic_registry_loader::json_to_registry_nbt_bytes(&biome.definition),
            });
        }
    }
    if !registrations.is_empty() {
        let has_replacements = registrations
            .iter()
            .any(|biome| biome.name.starts_with("minecraft:"));
        registrations.sort_unstable_by(|left, right| left.name.cmp(&right.name));
        pumpkin_data::biome_registry::install(registrations)?;
        if has_replacements {
            pumpkin_world::generation::validate_feature_order()?;
        }
        println!("Generación Fabric: {} biomas", saved.len());
    }
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pumpkin_data::biome_registry;
    use serde_json::json;

    #[test]
    fn vanilla_replacements_keep_ids_and_use_the_new_features() {
        let registration = |name: &str, features, spawn_rules| biome_registry::Registration {
            name: name.to_owned(),
            weather: Weather::new(false, 0.125, EngineModifier::None, 0.5),
            features,
            network_data: Vec::new().into_boxed_slice(),
            spawn_rules,
        };
        let rules = prepare_spawns(
            serde_json::from_value(json!({
                "spawns_by_category": {"monster":[
                    {"type":"minecraft:phantom","weight":5,"count":1},
                    {"type":"minecraft:endermite","weight":0,"count":2},
                    {"type":"minecraft:enderman","weight":10,"count":4}
                ]},
                "spawn_costs":{"phantom":{"energy_budget":0.12,"charge":1}}
            }))
            .unwrap(),
        )
        .unwrap();
        biome_registry::install(vec![
            registration("example:other", Vec::new(), None),
            registration(
                "minecraft:end_barrens",
                vec![vec![PlacedFeature::ForestRock]],
                Some(rules),
            ),
        ])
        .unwrap();
        let id = Biome::END_BARRENS.id;
        let replacement = biome_registry::by_name("minecraft:end_barrens").unwrap();
        assert_eq!(replacement.id, id);
        assert!(std::ptr::eq(
            replacement,
            biome_registry::by_id(id).unwrap()
        ));
        assert_eq!(replacement.registry_id, Biome::END_BARRENS.registry_id);
        assert_eq!(
            biome_registry::by_name("example:other").unwrap().id as usize,
            Biome::ALL.len()
        );
        assert!(std::ptr::eq(
            biome_registry::by_id(Biome::THE_END.id).unwrap(),
            Biome::from_id(Biome::THE_END.id).unwrap()
        ));
        assert_eq!(replacement.features, &[&[PlacedFeature::ForestRock][..]]);
        let roster = biome_registry::spawn_roster(id, MobCategory::MONSTER.id).unwrap();
        assert_eq!(roster.total_weight(), 15);
        assert_eq!(
            roster.pick(4).unwrap().r#type,
            EntityType::PHANTOM.resource_name
        );
        let enderman = roster.pick(5).unwrap();
        assert_eq!(enderman.r#type, EntityType::ENDERMAN.resource_name);
        assert_eq!((enderman.min_count, enderman.max_count), (4, 4));
        assert!(roster.pick(15).is_none());
        let cost =
            biome_registry::spawn_cost(replacement, EntityType::PHANTOM.resource_name).unwrap();
        assert_eq!((cost.energy_budget, cost.charge), (0.12, 1.0));
        assert!(biome_registry::spawn_roster(Biome::THE_END.id, MobCategory::MONSTER.id).is_none());
    }
}

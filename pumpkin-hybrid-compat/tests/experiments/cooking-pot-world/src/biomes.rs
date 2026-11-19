use std::{collections::BTreeMap, path::PathBuf};

use pumpkin_data::{
    biome::Biome, biome_registry::Registration, particle::Particle, placed_feature::PlacedFeature,
    sound::Sound,
};
use pumpkin_hybrid_compat::{
    Result,
    checksum::digest,
    worldgen::{FabricBiome, TemperatureModifier},
};
use pumpkin_util::biome::{TemperatureModifier as EngineModifier, Weather};
use pumpkin_world::generation::feature::placed_features::PLACED_FEATURES;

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
    use pumpkin_data::{biome::Biome, biome_registry, placed_feature::PlacedFeature};
    use pumpkin_util::biome::{TemperatureModifier, Weather};

    #[test]
    fn vanilla_replacements_keep_ids_and_use_the_new_features() {
        let registration = |name: &str, features| biome_registry::Registration {
            name: name.to_owned(),
            weather: Weather::new(false, 0.125, TemperatureModifier::None, 0.5),
            features,
            network_data: Vec::new().into_boxed_slice(),
        };
        biome_registry::install(vec![
            registration("example:other", Vec::new()),
            registration(
                "minecraft:end_barrens",
                vec![vec![PlacedFeature::ForestRock]],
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
    }
}

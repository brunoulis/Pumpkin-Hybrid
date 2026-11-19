use std::{collections::BTreeMap, path::PathBuf};

use pumpkin_data::{biome_registry::Registration, placed_feature::PlacedFeature};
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
        registrations.sort_unstable_by(|left, right| left.name.cmp(&right.name));
        pumpkin_data::biome_registry::install(registrations)?;
        println!("Generación Fabric: {} biomas", saved.len());
    }
    Ok(saved)
}

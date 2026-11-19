use std::{collections::HashMap, path::PathBuf};

use pumpkin_data::{
    configured_feature::ConfiguredFeature as ConfiguredKey, placed_feature::PlacedFeature as Key,
};
use pumpkin_hybrid_compat::{Result, worldgen::PlacedFeatureOverride};
use pumpkin_util::math::int_provider::IntProvider;
use pumpkin_world::generation::feature::{
    configured_features::CONFIGURED_FEATURES,
    placed_features::{
        CountPlacementModifier, Feature, PlacedFeature, PlacementModifier,
        install_placed_feature_overrides,
    },
};

pub(super) fn install(jars: Vec<(PathBuf, Vec<PlacedFeatureOverride>)>) -> Result<()> {
    let mut overrides = HashMap::new();
    for (jar, entries) in jars {
        for entry in entries {
            let placed = Key::from_name(&entry.name).ok_or_else(|| {
                format!(
                    "{}: placed_feature minecraft:{} desconocida",
                    jar.display(),
                    entry.name
                )
            })?;
            let configured = ConfiguredKey::from_name(&entry.configured_feature)
                .filter(|key| CONFIGURED_FEATURES.contains_key(key))
                .ok_or_else(|| {
                    format!(
                        "{}: configured_feature minecraft:{} no implementada",
                        jar.display(),
                        entry.configured_feature
                    )
                })?;
            let replacement = PlacedFeature {
                feature: Feature::Named(configured),
                placement: vec![PlacementModifier::Count(CountPlacementModifier {
                    count: IntProvider::Constant(i32::from(entry.count)),
                })],
            };
            if overrides.insert(placed, replacement).is_some() {
                return Err(format!(
                    "{}: placed_feature minecraft:{} duplicada",
                    jar.display(),
                    entry.name
                )
                .into());
            }
        }
    }
    if overrides.is_empty() {
        return Ok(());
    }
    let count = overrides.len();
    install_placed_feature_overrides(overrides)?;
    println!("Generación Fabric: {count} reemplazos de placed_feature");
    Ok(())
}

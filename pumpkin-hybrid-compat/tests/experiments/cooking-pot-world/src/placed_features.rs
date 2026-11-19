use std::{collections::HashMap, path::PathBuf};

use pumpkin_data::{
    configured_feature::ConfiguredFeature as ConfiguredKey, placed_feature::PlacedFeature as Key,
};
use pumpkin_hybrid_compat::{
    Result,
    worldgen::{HeightRange, PlacedFeatureOverride, Placement, VerticalAnchor},
};
use pumpkin_util::{
    math::int_provider::IntProvider,
    y_offset::{AboveBottom, Absolute, BelowTop, YOffset},
};
use pumpkin_world::generation::{
    feature::{
        configured_features::{CONFIGURED_FEATURES, ConfiguredFeature},
        placed_features::{
            BiomePlacementModifier, CountPlacementModifier, Feature, HeightRangePlacementModifier,
            PlacedFeature, PlacementModifier, RarityFilterPlacementModifier,
            SquarePlacementModifier, install_placed_feature_overrides,
        },
    },
    height_provider::{HeightProvider, TrapezoidHeightProvider, UniformHeightProvider},
};

fn vertical_anchor(anchor: VerticalAnchor) -> YOffset {
    match anchor {
        VerticalAnchor::Absolute { absolute } => YOffset::Absolute(Absolute { absolute }),
        VerticalAnchor::AboveBottom { above_bottom } => {
            YOffset::AboveBottom(AboveBottom { above_bottom })
        }
        VerticalAnchor::BelowTop { below_top } => YOffset::BelowTop(BelowTop { below_top }),
    }
}

fn modifier(placement: Placement) -> PlacementModifier {
    match placement {
        Placement::Count { count } => PlacementModifier::Count(CountPlacementModifier {
            count: IntProvider::Constant(i32::from(count)),
        }),
        Placement::InSquare {} => PlacementModifier::InSquare(SquarePlacementModifier),
        Placement::Biome {} => PlacementModifier::Biome(BiomePlacementModifier),
        Placement::RarityFilter { chance } => {
            PlacementModifier::RarityFilter(RarityFilterPlacementModifier { chance })
        }
        Placement::HeightRange { height } => {
            let height = match height {
                HeightRange::Uniform {
                    min_inclusive,
                    max_inclusive,
                } => HeightProvider::Uniform(UniformHeightProvider {
                    min_inclusive: vertical_anchor(min_inclusive),
                    max_inclusive: vertical_anchor(max_inclusive),
                }),
                HeightRange::Trapezoid {
                    min_inclusive,
                    max_inclusive,
                    plateau,
                } => HeightProvider::Trapezoid(TrapezoidHeightProvider {
                    min_inclusive: vertical_anchor(min_inclusive),
                    max_inclusive: vertical_anchor(max_inclusive),
                    plateau: plateau.map(i32::from),
                }),
            };
            PlacementModifier::HeightRange(HeightRangePlacementModifier { height })
        }
    }
}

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
                .filter(|key| {
                    CONFIGURED_FEATURES
                        .get(key)
                        .is_some_and(|feature| !matches!(feature, ConfiguredFeature::SculkPatch(_)))
                })
                .ok_or_else(|| {
                    format!(
                        "{}: configured_feature minecraft:{} no implementada",
                        jar.display(),
                        entry.configured_feature
                    )
                })?;
            let replacement = PlacedFeature {
                feature: Feature::Named(configured),
                placement: entry.placement.into_iter().map(modifier).collect(),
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

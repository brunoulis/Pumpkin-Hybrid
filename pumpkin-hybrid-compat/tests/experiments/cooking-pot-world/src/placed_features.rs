use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
};

use pumpkin_data::{
    configured_feature::ConfiguredFeature as ConfiguredKey, placed_feature::PlacedFeature as Key,
};
use pumpkin_hybrid_compat::{
    Result,
    worldgen::{
        FabricConfiguredFeature, FabricPlacedFeature, HeightRange, Placement, VerticalAnchor,
    },
};
use pumpkin_util::{
    math::int_provider::IntProvider,
    y_offset::{AboveBottom, Absolute, BelowTop, YOffset},
};
use pumpkin_world::generation::{
    feature::{
        configured_features::{CONFIGURED_FEATURES, ConfiguredFeature},
        features::chorus_plant::ChorusPlantFeature,
        placed_features::{
            BiomePlacementModifier, CountOnEveryLayerPlacementModifier, CountPlacementModifier,
            Feature, HeightRangePlacementModifier, PlacedFeature, PlacementModifier,
            RarityFilterPlacementModifier, SquarePlacementModifier,
            install_placed_feature_overrides,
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
        Placement::CountOnEveryLayer { count } => {
            PlacementModifier::CountOnEveryLayer(CountOnEveryLayerPlacementModifier {
                count: IntProvider::Constant(i32::from(count)),
            })
        }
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

pub(super) fn install(
    jars: Vec<(
        PathBuf,
        Vec<FabricPlacedFeature>,
        BTreeMap<String, FabricConfiguredFeature>,
    )>,
) -> Result<BTreeMap<String, (Key, String)>> {
    let mut configured_features = BTreeMap::new();
    for (jar, _, definitions) in &jars {
        for (id, definition) in definitions {
            if configured_features
                .insert(id.clone(), *definition)
                .is_some()
            {
                return Err(format!("{}: feature {id} duplicada", jar.display()).into());
            }
        }
    }
    let mut placed_features = BTreeMap::new();
    let mut overrides = HashMap::new();
    for (jar, entries, _) in jars {
        for entry in entries {
            let placed = if entry.name.starts_with("minecraft:") {
                Key::from_name(&entry.name).ok_or_else(|| {
                    format!(
                        "{}: placed_feature {} desconocida",
                        jar.display(),
                        entry.name
                    )
                })?
            } else {
                Key::Dynamic(entry.name.clone().leak())
            };
            let feature = if let Some(name) = entry.configured_feature.strip_prefix("minecraft:") {
                let configured = ConfiguredKey::from_name(name)
                    .filter(|key| {
                        CONFIGURED_FEATURES.get(key).is_some_and(|feature| {
                            !matches!(feature, ConfiguredFeature::SculkPatch(_))
                        })
                    })
                    .ok_or_else(|| {
                        format!(
                            "{}: feature {} no implementada",
                            jar.display(),
                            entry.configured_feature
                        )
                    })?;
                Feature::Named(configured)
            } else {
                let configured = configured_features
                    .get(&entry.configured_feature)
                    .ok_or_else(|| {
                        format!(
                            "{}: feature {} desconocida",
                            jar.display(),
                            entry.configured_feature
                        )
                    })?;
                match configured {
                    FabricConfiguredFeature::ChorusPlant {} => Feature::Inlined(Box::new(
                        ConfiguredFeature::ChorusPlant(ChorusPlantFeature),
                    )),
                }
            };
            let replacement = PlacedFeature {
                feature,
                placement: entry.placement.into_iter().map(modifier).collect(),
            };
            if overrides.insert(placed, replacement).is_some() {
                return Err(
                    format!("{}: placed_feature {} duplicada", jar.display(), entry.name).into(),
                );
            }
            placed_features.insert(entry.name, (placed, entry.fingerprint));
        }
    }
    if !overrides.is_empty() {
        let count = overrides.len();
        install_placed_feature_overrides(overrides)?;
        println!("Generación Fabric: {count} placed_feature");
    }
    Ok(placed_features)
}

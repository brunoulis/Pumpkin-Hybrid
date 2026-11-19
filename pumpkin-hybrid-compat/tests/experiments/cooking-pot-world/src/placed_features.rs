use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
};

use pumpkin_data::{
    Block, BlockDirection,
    configured_feature::ConfiguredFeature as ConfiguredKey,
    dynamic_tag,
    placed_feature::PlacedFeature as Key,
    tag::{RegistryKey, get_tag_ids, get_tag_values},
};
use pumpkin_hybrid_compat::{
    Result,
    checksum::digest,
    worldgen::{
        BlockSet, ColumnDirection, FabricConfiguredFeature, FabricPlacedFeature, FeatureDefinition,
        FeaturePredicate, FeatureSource, HeightRange, PlacedDefinition, Placement, StateProvider,
        VerticalAnchor,
    },
};
use pumpkin_util::{
    math::{int_provider::IntProvider, pool::Weighted, vector3::Vector3},
    y_offset::{AboveBottom, Absolute, BelowTop, YOffset},
};
use pumpkin_world::generation::{
    block_predicate::{
        BlockPredicate, MatchingBlockTagPredicate, MatchingBlocksBlockPredicate,
        MatchingBlocksWrapper, OffsetBlocksBlockPredicate,
    },
    block_state_provider::{BlockStateProvider, SimpleStateProvider, WeightedBlockStateProvider},
    feature::{
        configured_features::{CONFIGURED_FEATURES, ConfiguredFeature},
        features::{
            block_column::{BlockColumnFeature, Layer},
            chorus_plant::ChorusPlantFeature,
            simple_block::SimpleBlockFeature,
            vegetation_patch::VegetationPatchFeature,
        },
        placed_features::{
            BiomePlacementModifier, BlockFilterPlacementModifier,
            CountOnEveryLayerPlacementModifier, CountPlacementModifier, Feature,
            HeightRangePlacementModifier, PlacedFeature, PlacementModifier,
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

fn modifier(placement: Placement, sources: &mut String) -> Result<PlacementModifier> {
    Ok(match placement {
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
        Placement::BlockPredicateFilter { predicate } => {
            PlacementModifier::BlockPredicateFilter(BlockFilterPlacementModifier {
                predicate: block_predicate(&predicate, sources)?,
            })
        }
    })
}

fn tag_predicate(
    tag: &str,
    offset: OffsetBlocksBlockPredicate,
    sources: &mut String,
) -> Result<BlockPredicate> {
    let ids = get_tag_ids(RegistryKey::Block, tag);
    let dynamic = dynamic_tag::with_ids(RegistryKey::Block, tag, <[u16]>::to_vec);
    if ids.is_none() && dynamic.is_none() {
        return Err(format!("etiqueta de bloques #{tag} desconocida").into());
    }
    let ids = ids.unwrap_or_default();
    let mut members: Vec<_> = ids
        .iter()
        .copied()
        .chain(dynamic.into_iter().flatten())
        .collect();
    members.sort_unstable();
    members.dedup();
    let bytes = serde_json::to_vec(&members)?;
    sources.push_str(&digest(bytes.as_slice())?);
    let names = get_tag_values(RegistryKey::Block, tag).unwrap_or_default();
    Ok(BlockPredicate::MatchingBlockTag(
        MatchingBlockTagPredicate {
            offset,
            tag: (names, ids, tag.to_owned().leak()),
        },
    ))
}

fn block_set(
    blocks: &BlockSet,
    offset: OffsetBlocksBlockPredicate,
    sources: &mut String,
) -> Result<BlockPredicate> {
    let validate = |id: &str| {
        Block::from_name(id)
            .map(|block| block.name.to_owned())
            .ok_or_else(|| format!("bloque {id} desconocido"))
    };
    let blocks = match blocks {
        BlockSet::One(id) if id.starts_with('#') => {
            return tag_predicate(&id[1..], offset, sources);
        }
        BlockSet::One(id) => MatchingBlocksWrapper::Single(validate(id)?),
        BlockSet::Many(ids) => MatchingBlocksWrapper::Multiple(
            ids.iter()
                .map(|id| validate(id))
                .collect::<std::result::Result<_, _>>()?,
        ),
    };
    Ok(BlockPredicate::MatchingBlocks(
        MatchingBlocksBlockPredicate { offset, blocks },
    ))
}

fn block_predicate(predicate: &FeaturePredicate, sources: &mut String) -> Result<BlockPredicate> {
    let offset = |[x, y, z]: [i32; 3]| OffsetBlocksBlockPredicate {
        offset: Some(Vector3::new(x, y, z)),
    };
    match predicate {
        FeaturePredicate::True {} => Ok(BlockPredicate::AlwaysTrue),
        FeaturePredicate::MatchingBlocks {
            offset: relative,
            blocks,
        } => block_set(blocks, offset(*relative), sources),
        FeaturePredicate::MatchingBlockTag {
            offset: relative,
            tag,
        } => tag_predicate(tag, offset(*relative), sources),
    }
}

fn state_provider(provider: &StateProvider) -> Result<BlockStateProvider> {
    let block_state = super::material::block_state;
    Ok(match provider {
        StateProvider::Simple { state } => BlockStateProvider::Simple(SimpleStateProvider {
            state: block_state(state.clone())?,
        }),
        StateProvider::Weighted { entries } => {
            BlockStateProvider::Weighted(WeightedBlockStateProvider {
                entries: entries
                    .iter()
                    .map(|entry| {
                        Ok(Weighted {
                            data: block_state(entry.data.clone())?,
                            weight: entry.weight,
                        })
                    })
                    .collect::<Result<_>>()?,
            })
        }
    })
}

struct Compiler<'a> {
    definitions: BTreeMap<&'a str, &'a FabricConfiguredFeature>,
}

impl Compiler<'_> {
    fn placed(
        &self,
        definition: &PlacedDefinition,
        sources: &mut String,
        depth: usize,
    ) -> Result<PlacedFeature> {
        if depth > 24 {
            return Err("ciclo o demasiados niveles de decoraciones anidadas".into());
        }
        let feature = match &definition.feature {
            FeatureSource::Named(id) => {
                if let Some(name) = id.strip_prefix("minecraft:") {
                    let key = ConfiguredKey::from_name(name)
                        .filter(|key| {
                            CONFIGURED_FEATURES.get(key).is_some_and(|feature| {
                                !matches!(feature, ConfiguredFeature::SculkPatch(_))
                            })
                        })
                        .ok_or_else(|| format!("feature {id} no implementada"))?;
                    Feature::Named(key)
                } else {
                    let entry = self
                        .definitions
                        .get(id.as_str())
                        .ok_or_else(|| format!("feature {id} desconocida"))?;
                    if !matches!(entry.definition, FeatureDefinition::ChorusPlant {}) {
                        // The previous host saved chorus using only the placed definition.
                        sources.push_str(&entry.fingerprint);
                    }
                    Feature::Inlined(Box::new(self.feature(&entry.definition, sources, depth)?))
                }
            }
            FeatureSource::Inline(feature) => {
                Feature::Inlined(Box::new(self.feature(feature, sources, depth)?))
            }
        };
        let placement = definition
            .placement
            .iter()
            .cloned()
            .map(|entry| modifier(entry, sources))
            .collect::<Result<_>>()?;
        Ok(PlacedFeature { feature, placement })
    }

    fn feature(
        &self,
        definition: &FeatureDefinition,
        sources: &mut String,
        depth: usize,
    ) -> Result<ConfiguredFeature> {
        Ok(match definition {
            FeatureDefinition::ChorusPlant {} => ConfiguredFeature::ChorusPlant(ChorusPlantFeature),
            FeatureDefinition::NoOp {} => ConfiguredFeature::NoOp,
            FeatureDefinition::SimpleBlock {
                to_place,
                schedule_tick,
            } => ConfiguredFeature::SimpleBlock(SimpleBlockFeature {
                to_place: state_provider(to_place)?,
                schedule_tick: *schedule_tick,
            }),
            FeatureDefinition::BlockColumn {
                direction,
                layers,
                allowed_placement,
                prioritize_tip,
            } => {
                let direction = match direction {
                    ColumnDirection::Up => BlockDirection::Up,
                    ColumnDirection::Down => BlockDirection::Down,
                    ColumnDirection::North => BlockDirection::North,
                    ColumnDirection::South => BlockDirection::South,
                    ColumnDirection::East => BlockDirection::East,
                    ColumnDirection::West => BlockDirection::West,
                };
                ConfiguredFeature::BlockColumn(BlockColumnFeature {
                    direction,
                    layers: layers
                        .iter()
                        .map(|layer| {
                            Ok(Layer {
                                height: layer.height.clone(),
                                provider: state_provider(&layer.provider)?,
                            })
                        })
                        .collect::<Result<_>>()?,
                    allowed_placement: block_predicate(allowed_placement, sources)?,
                    prioritize_tip: *prioritize_tip,
                })
            }
            FeatureDefinition::VegetationPatch {
                replaceable,
                ground_state,
                vegetation_feature,
                surface,
                depth: patch_depth,
                extra_bottom_block_chance,
                vertical_range,
                vegetation_chance,
                xz_radius,
                extra_edge_column_chance,
            } => {
                use pumpkin_util::math::vertical_surface_type::VerticalSurfaceType;
                ConfiguredFeature::VegetationPatch(VegetationPatchFeature {
                    replaceable: block_set(
                        replaceable,
                        OffsetBlocksBlockPredicate { offset: None },
                        sources,
                    )?,
                    ground_state: state_provider(ground_state)?,
                    vegetation_feature: Box::new(self.placed(
                        vegetation_feature,
                        sources,
                        depth + 1,
                    )?),
                    surface: match surface {
                        VerticalSurfaceType::Floor => VerticalSurfaceType::Floor,
                        VerticalSurfaceType::Ceiling => VerticalSurfaceType::Ceiling,
                    },
                    depth: patch_depth.clone(),
                    extra_bottom_block_chance: *extra_bottom_block_chance,
                    vertical_range: i32::from(*vertical_range),
                    vegetation_chance: *vegetation_chance,
                    xz_radius: xz_radius.clone(),
                    extra_edge_column_chance: *extra_edge_column_chance,
                })
            }
        })
    }
}

pub(super) fn install(
    jars: Vec<(
        PathBuf,
        Vec<FabricPlacedFeature>,
        BTreeMap<String, FabricConfiguredFeature>,
    )>,
) -> Result<BTreeMap<String, (Key, String)>> {
    let mut compiler = Compiler {
        definitions: BTreeMap::new(),
    };
    for (jar, _, definitions) in &jars {
        for (id, definition) in definitions {
            if compiler
                .definitions
                .insert(id.as_str(), definition)
                .is_some()
            {
                return Err(format!("{}: feature {id} duplicada", jar.display()).into());
            }
        }
    }
    let mut placed_features = BTreeMap::new();
    let mut overrides = HashMap::new();
    for (jar, entries, _) in &jars {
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
            let mut sources = entry.fingerprint.clone();
            let replacement = compiler
                .placed(&entry.definition, &mut sources, 0)
                .map_err(|error| {
                    format!("{}: placed_feature {}: {error}", jar.display(), entry.name)
                })?;
            let fingerprint = if sources.len() == entry.fingerprint.len() {
                sources
            } else {
                digest(sources.as_bytes())?
            };
            if overrides.insert(placed, replacement).is_some() {
                return Err(
                    format!("{}: placed_feature {} duplicada", jar.display(), entry.name).into(),
                );
            }
            placed_features.insert(entry.name.clone(), (placed, fingerprint));
        }
    }
    if !overrides.is_empty() {
        let count = overrides.len();
        install_placed_feature_overrides(overrides)?;
        println!("Generación Fabric: {count} placed_feature");
    }
    Ok(placed_features)
}

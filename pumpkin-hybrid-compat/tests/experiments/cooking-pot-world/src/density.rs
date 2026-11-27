use pumpkin_data::{
    Block,
    chunk::DoublePerlinNoiseParameters,
    noise_router::{
        Axis, BaseMultiNoiseRouter, BaseNoiseFunctionComponent as Component, BaseNoiseRouter,
        BaseNoiseRouters, BaseSurfaceEstimator, BaseVeinRouter, BinaryData, BinaryOperation,
        ClampData, DistanceMetric, DistanceToPointData, FindTopSurfaceData, GradientData,
        InterpolatedNoiseSamplerData, NoiseData, RangeChoiceData, ShiftedNoiseData, SplinePoint,
        SplineRepr, Tiling, UnaryData, UnaryOperation, WrapperType,
    },
    noise_settings::{GenerationShapeConfig, NoiseSettings},
};
use pumpkin_hybrid_compat::{
    Result,
    worldgen::{
        Binary, CompiledNoiseRouter, DensityAxis, DensityNode, DistanceMetric as DensityMetric,
        NoiseNormalization as JsonNormalization, NoiseRegistry, Spline, SplineValue,
        Tiling as DensityTiling, Unary,
    },
};
use pumpkin_util::{
    math::java_string_hash,
    noise::perlin::{NoiseNormalization, NormalNoiseOptions},
};
use pumpkin_world::generation::generator::{
    CustomAquiferSettings, CustomNoiseSettings, SurfaceRules, install_custom_noise,
    install_surface_overrides,
};
use std::collections::BTreeMap;

pub(super) fn install(registry: NoiseRegistry) -> Result<BTreeMap<String, String>> {
    let mut settings = BTreeMap::new();
    let mut fingerprints = BTreeMap::new();
    let parameters: BTreeMap<_, _> = registry
        .parameters
        .iter()
        .enumerate()
        .map(|(index, (name, settings))| {
            let hash = md5::compute(name.as_bytes());
            let mut noise = DoublePerlinNoiseParameters::new(
                DoublePerlinNoiseParameters::COUNT + index,
                settings.base_octave,
                if settings.amplitude_modifiers.is_empty() {
                    vec![1.0; usize::from(settings.octave_count)].leak()
                } else {
                    settings.amplitude_modifiers.clone().leak()
                },
                u64::from_be_bytes(hash[0..8].try_into().expect("MD5 first half")),
                u64::from_be_bytes(hash[8..16].try_into().expect("MD5 second half")),
                java_string_hash(name),
            );
            noise.options = Some(NormalNoiseOptions {
                base_amplitude: settings.base_amplitude,
                normalization: match settings.normalize {
                    JsonNormalization::Enabled(true) => NoiseNormalization::Enabled,
                    JsonNormalization::Enabled(false) => NoiseNormalization::Disabled,
                    JsonNormalization::Mode(_) => NoiseNormalization::Legacy,
                },
            });
            (name.as_str(), noise)
        })
        .collect();
    let replacements = registry
        .materials
        .compile_replacements(&registry.parameters)?;
    let surface_overrides = if replacements.is_empty() {
        BTreeMap::new()
    } else {
        super::material::lower_replacements(replacements, &parameters)?
    };
    for (id, definition) in &registry.settings {
        let result = (|| -> Result<_> {
            let mut router = definition.compile(&registry)?;
            let fingerprint = std::mem::take(&mut router.fingerprint);
            let default_block = super::material::block_state(definition.default_block.clone())?;
            let default_fluid = super::material::block_state(definition.default_fluid.clone())?;
            if ![Block::AIR, Block::WATER, Block::LAVA]
                .iter()
                .any(|block| block.default_state.id == default_fluid.id)
            {
                return Err("fluido base fuera del contrato de estados por defecto".into());
            }
            let (router, surface_rule, aquifer, material_density) =
                lower_router(router, &parameters, &surface_overrides)?;
            Ok((
                CustomNoiseSettings {
                    settings: NoiseSettings {
                        aquifers_enabled: aquifer.is_some(),
                        ore_veins_enabled: false,
                        legacy_random_source: definition.legacy_random_source,
                        sea_level: definition.sea_level,
                        default_block,
                        default_fluid,
                        shape: GenerationShapeConfig {
                            min_y: definition.noise.min_y,
                            height: definition.noise.height,
                            size_horizontal: 1,
                            size_vertical: 1,
                        },
                        spawn_target: &[],
                    },
                    surface_rule,
                    router,
                    aquifer,
                    material_density,
                },
                fingerprint,
            ))
        })()
        .map_err(|error| format!("{id}: {error}"))?;
        let (custom, fingerprint) = result;
        fingerprints.insert(id.clone(), fingerprint);
        settings.insert(id.clone(), custom);
    }
    if !settings.is_empty() {
        install_custom_noise(settings)?;
    }
    if !surface_overrides.is_empty() {
        install_surface_overrides(surface_overrides)?;
    }
    Ok(fingerprints)
}

fn lower_router(
    mut router: CompiledNoiseRouter,
    parameters: &BTreeMap<&str, DoublePerlinNoiseParameters>,
    overrides: &BTreeMap<&str, SurfaceRules<'static>>,
) -> Result<(
    BaseNoiseRouters,
    SurfaceRules<'static>,
    Option<CustomAquiferSettings>,
    &'static [Component],
)> {
    let material = super::material::lower(router.material, parameters, overrides)?;
    let aquifer_surface = router
        .aquifer
        .as_ref()
        .and_then(|aquifer| aquifer.surface.as_deref());
    for node in router
        .terrain
        .iter()
        .chain(&router.surface)
        .chain(&router.climate)
        .chain(aquifer_surface.unwrap_or_default())
        .chain(&router.material_density)
    {
        if let DensityNode::Noise { id, .. } = node
            && noise_parameters(id, parameters).is_none()
        {
            return Err(format!("parámetros de ruido desconocidos {id}").into());
        }
    }
    let zero = router.terrain.len();
    router.terrain.push(DensityNode::Constant(0.0));
    let [barrier, floodedness, spread, lava] =
        router.aquifer.as_ref().map_or([zero; 4], |aquifer| {
            [
                aquifer.barrier,
                aquifer.floodedness,
                aquifer.spread,
                aquifer.lava,
            ]
        });
    let aquifer = router.aquifer.map(|aquifer| CustomAquiferSettings {
        exclusion: aquifer.exclusion,
        surface: aquifer.surface.map(|nodes| BaseSurfaceEstimator {
            full_component_stack: lower_stack(nodes, parameters),
        }),
    });
    let [temperature, vegetation, continents, erosion, depth, ridges] = router.climate_outputs;
    let material_density = lower_stack(router.material_density, parameters);
    let router = BaseNoiseRouters {
        noise: BaseNoiseRouter {
            full_component_stack: lower_stack(router.terrain, parameters),
            barrier_noise: barrier,
            fluid_level_floodedness_noise: floodedness,
            fluid_level_spread_noise: spread,
            lava_noise: lava,
            erosion: router.erosion,
            depth: router.depth,
            final_density: router.final_density,
            vein_toggle: zero,
            vein_ridged: zero,
            vein_gap: zero,
        },
        vein: BaseVeinRouter {
            full_component_stack: &[Component::Constant { value: 0.0 }],
            vein_toggle: 0,
            vein_ridged: 0,
            vein_gap: 0,
        },
        surface_estimator: BaseSurfaceEstimator {
            full_component_stack: lower_stack(router.surface, parameters),
        },
        multi_noise: BaseMultiNoiseRouter {
            full_component_stack: lower_stack(router.climate, parameters),
            temperature,
            vegetation,
            continents,
            erosion,
            depth,
            ridges,
        },
    };
    Ok((router, material, aquifer, material_density))
}

pub(super) fn noise_parameters(
    id: &str,
    parameters: &BTreeMap<&str, DoublePerlinNoiseParameters>,
) -> Option<DoublePerlinNoiseParameters> {
    parameters.get(id).copied().or_else(|| {
        DoublePerlinNoiseParameters::id_to_parameters(id.strip_prefix("minecraft:")?).copied()
    })
}

fn lower_stack(
    nodes: Vec<DensityNode>,
    parameters: &BTreeMap<&str, DoublePerlinNoiseParameters>,
) -> &'static [Component] {
    // Pumpkin's base router expects immutable tables that live for the server process.
    nodes
        .into_iter()
        .map(|node| match node {
            DensityNode::Constant(value) => Component::Constant { value },
            DensityNode::FindTopSurface {
                density,
                upper_bound,
                lower_bound,
                cell_height,
            } => Component::FindTopSurface {
                density_index: density,
                upper_bound_index: upper_bound,
                data: Box::leak(Box::new(FindTopSurfaceData {
                    lower_bound,
                    cell_height,
                })),
            },
            DensityNode::Gradient(gradient) => Component::Gradient {
                data: Box::leak(Box::new(GradientData {
                    axis: axis(gradient.axis),
                    tiling: match gradient.tiling {
                        DensityTiling::ClampToEdge => Tiling::ClampToEdge,
                        DensityTiling::Repeat => Tiling::Repeat,
                        DensityTiling::MirroredRepeat => Tiling::MirroredRepeat,
                    },
                    from_coordinate: gradient.from_coordinate,
                    to_coordinate: gradient.to_coordinate,
                    from_value: gradient.from_value,
                    to_value: gradient.to_value,
                })),
            },
            DensityNode::Binary(op, argument1_index, argument2_index) => Component::Binary {
                argument1_index,
                argument2_index,
                data: Box::leak(Box::new(BinaryData {
                    operation: match op {
                        Binary::Add => BinaryOperation::Add,
                        Binary::Sub => BinaryOperation::Sub,
                        Binary::Mul => BinaryOperation::Mul,
                        Binary::Min => BinaryOperation::Min,
                        Binary::Max => BinaryOperation::Max,
                        Binary::Div => BinaryOperation::Div,
                    },
                })),
            },
            DensityNode::Unary(op, input_index) => Component::Unary {
                input_index,
                data: Box::leak(Box::new(UnaryData {
                    operation: match op {
                        Unary::Abs => UnaryOperation::Abs,
                        Unary::Negate => UnaryOperation::Negate,
                        Unary::Square => UnaryOperation::Square,
                        Unary::Cube => UnaryOperation::Cube,
                        Unary::HalfNegative => UnaryOperation::HalfNegative,
                        Unary::QuarterNegative => UnaryOperation::QuarterNegative,
                        Unary::Squeeze => UnaryOperation::Squeeze,
                    },
                })),
            },
            DensityNode::Clamp { input, min, max } => Component::Clamp {
                input_index: input,
                data: Box::leak(Box::new(ClampData {
                    min_value: min,
                    max_value: max,
                })),
            },
            DensityNode::Lerp {
                alpha,
                first,
                second,
            } => Component::Lerp {
                alpha_index: alpha,
                first_index: first,
                second_index: second,
            },
            DensityNode::RangeChoice {
                input,
                min_inclusive,
                max_exclusive,
                when_in_range,
                when_out_of_range,
            } => Component::RangeChoice {
                input_index: input,
                when_in_range_index: when_in_range,
                when_out_range_index: when_out_of_range,
                data: Box::leak(Box::new(RangeChoiceData {
                    min_inclusive,
                    max_exclusive,
                })),
            },
            DensityNode::IntervalSelect {
                input,
                thresholds,
                functions,
            } => Component::IntervalSelect {
                input_index: input,
                thresholds: thresholds.leak(),
                functions_indices: functions.leak(),
            },
            DensityNode::Slice {
                input,
                axis: coordinate_axis,
                coordinate,
            } => Component::Slice {
                input_index: input,
                axis: axis(coordinate_axis),
                coordinate,
            },
            DensityNode::Interpolated {
                input,
                cell_size_xz,
                cell_size_y,
            } => Component::Wrapper {
                input_index: input,
                wrapper: WrapperType::Interpolated {
                    cell_size_xz,
                    cell_size_y,
                },
            },
            DensityNode::Noise {
                id,
                xz_scale,
                y_scale,
                shifts,
            } => {
                let noise_id =
                    noise_parameters(&id, parameters).expect("validated noise parameters");
                if let Some([shift_x_index, shift_y_index, shift_z_index]) = shifts {
                    Component::ShiftedNoise {
                        shift_x_index,
                        shift_y_index,
                        shift_z_index,
                        data: Box::leak(Box::new(ShiftedNoiseData {
                            noise_id,
                            xz_scale,
                            y_scale,
                        })),
                    }
                } else {
                    Component::Noise {
                        data: Box::leak(Box::new(NoiseData {
                            noise_id,
                            xz_scale,
                            y_scale,
                        })),
                    }
                }
            }
            DensityNode::OldBlendedNoise(noise) => Component::InterpolatedNoiseSampler {
                data: Box::leak(Box::new(InterpolatedNoiseSamplerData {
                    xz_scale: noise.xz_scale,
                    y_scale: noise.y_scale,
                    xz_factor: noise.xz_factor,
                    y_factor: noise.y_factor,
                    smear_scale_multiplier: noise.smear_scale_multiplier,
                })),
            },
            DensityNode::Cache(input_index) => Component::Wrapper {
                input_index,
                wrapper: WrapperType::Cache,
            },
            DensityNode::Spline(spline) => Component::Spline {
                spline: Box::leak(Box::new(lower_spline(spline))),
            },
            DensityNode::DistanceToPoint { point, metric } => Component::DistanceToPoint {
                data: Box::leak(Box::new(DistanceToPointData {
                    point,
                    metric: match metric {
                        DensityMetric::Euclidean => DistanceMetric::Euclidean,
                        DensityMetric::EuclideanSquared => DistanceMetric::EuclideanSquared,
                        DensityMetric::Manhattan => DistanceMetric::Manhattan,
                        DensityMetric::Chebyshev => DistanceMetric::Chebyshev,
                    },
                })),
            },
            DensityNode::ShiftX => Component::ShiftA {
                noise_id: DoublePerlinNoiseParameters::OFFSET,
            },
            DensityNode::ShiftZ => Component::ShiftB {
                noise_id: DoublePerlinNoiseParameters::OFFSET,
            },
            DensityNode::BlendDensity(input_index) => Component::BlendDensity { input_index },
            DensityNode::BlendAlpha => Component::BlendAlpha,
            DensityNode::BlendOffset => Component::BlendOffset,
            DensityNode::Beardifier => Component::Beardifier,
        })
        .collect::<Vec<_>>()
        .leak()
}

fn lower_spline(spline: Spline) -> SplineRepr {
    SplineRepr::Standard {
        location_function_index: spline.coordinate,
        points: spline
            .points
            .into_iter()
            .map(|point| {
                let value = match point.value {
                    SplineValue::Fixed(value) => SplineRepr::Fixed { value },
                    SplineValue::Curve(curve) => lower_spline(curve),
                };
                SplinePoint {
                    location: point.location,
                    derivative: point.derivative,
                    value: Box::leak(Box::new(value)),
                }
            })
            .collect::<Vec<_>>()
            .leak(),
    }
}

fn axis(axis: DensityAxis) -> Axis {
    match axis {
        DensityAxis::X => Axis::X,
        DensityAxis::Y => Axis::Y,
        DensityAxis::Z => Axis::Z,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pumpkin_data::dimension::Dimension;
    use pumpkin_util::math::vector3::Vector3;
    use pumpkin_util::world_seed::Seed;
    use pumpkin_world::{
        ProtoChunk,
        generation::{
            generator::{VanillaGenerator, WorldGenerator},
            noise::router::{
                chunk_noise_router::ChunkNoiseRouter,
                surface_height_sampler::{
                    SurfaceHeightEstimateSampler, SurfaceHeightSamplerBuilderOptions,
                },
            },
        },
    };
    use serde_json::json;

    #[test]
    fn named_density_changes_generated_blocks_and_tracks_transitive_resources() {
        let mut registry = NoiseRegistry::default();
        let settings =
            serde_json::from_value::<pumpkin_hybrid_compat::worldgen::NoiseSettings>(json!({
                "sea_level": 0,
                "default_block": {"id": "minecraft:basalt", "properties":{"axis":"x"}},
                "default_fluid": {"id": "minecraft:air"},
                "noise": {"min_y": 0, "height": 128},
                "material_rule": "minecraft:end",
                "noise_router": {
                    "final_density": "shelf:terrain", "chunk_surface_level": 0,
                    "temperature": 0, "vegetation": 0, "continents": 0,
                    "erosion": 0, "depth": 0, "ridges": 0
                },
                "spawn_target": []
            }))
            .unwrap();
        registry.functions.insert(
            "shelf:terrain".into(),
            json!({
                "type": "minecraft:add", "left": "library:layer", "right": 0.25
            }),
        );
        let mut layer = json!({
            "type": "minecraft:gradient", "axis": "y",
            "from_coordinate": 0, "to_coordinate": 64, "from_value": 1, "to_value": -1
        });
        registry
            .functions
            .insert("library:layer".into(), layer.clone());
        let original = settings.compile(&registry).unwrap().fingerprint;
        registry.functions.insert("other:unused".into(), json!(8));
        assert_eq!(settings.compile(&registry).unwrap().fingerprint, original);
        layer["from_value"] = json!(2);
        registry.functions.insert("library:layer".into(), layer);
        let changed = settings.compile(&registry).unwrap().fingerprint;
        assert_ne!(original, changed);

        let mut aquifer = serde_json::to_value(&settings).unwrap();
        aquifer["aquifers"] = json!({
            "barrier":0, "fluid_level_floodedness":0.5, "fluid_level_spread":0,
            "lava":{"type":"minecraft:noise","noise":"minecraft:aquifer_lava","xz_scale":1,"y_scale":1},
            "exclusion":1, "surface_level":44.75
        });
        registry.settings.insert(
            "shelf:aquifer".into(),
            serde_json::from_value(aquifer).unwrap(),
        );
        registry.settings.insert("shelf:custom".into(), settings);
        assert_eq!(install(registry).unwrap()["shelf:custom"], changed);
        let world = WorldGenerator::Noise(Box::new(VanillaGenerator::new_with_settings(
            Seed(881),
            Dimension::THE_END,
            Some("shelf:custom"),
        )));
        let WorldGenerator::Noise(generator) = &world else {
            unreachable!()
        };
        let mut chunk = ProtoChunk::new(0, 0, &world);
        chunk.step_to_biomes(generator);
        chunk.set_structure_starts(generator);
        chunk.set_structure_references(generator);
        chunk.step_to_noise(generator);
        let state = chunk.get_block_state_raw(8, 47, 8);
        assert_eq!(state.to_block_id(), Block::BASALT.id);
        let axis = pumpkin_data::Property::from_str_pair("axis", "x").unwrap();
        assert!(
            Block::BASALT
                .properties(state)
                .unwrap()
                .to_props()
                .contains(&axis)
        );
        assert_eq!(
            chunk.get_block_state_raw(8, 48, 8),
            Block::AIR.default_state.id
        );
        let aquifer = VanillaGenerator::new_with_settings(
            Seed(881),
            Dimension::THE_END,
            Some("shelf:aquifer"),
        );
        assert!(aquifer.settings.aquifers_enabled);
        let mut noise = ChunkNoiseRouter::generate_aquifer(&aquifer.base_router.noise);
        let pos = Vector3::new(-19, 12, 23);
        assert!(noise.excludes_aquifer(&pos));
        assert_eq!(noise.fluid_level_floodedness_noise(&pos), 0.5);
        let mut surface = SurfaceHeightEstimateSampler::generate(
            aquifer.base_router.aquifer_surface_estimator(),
            &SurfaceHeightSamplerBuilderOptions::new(0, 127, 4),
        );
        assert_eq!(surface.estimate_height(pos.x, pos.z), 44);
    }
}

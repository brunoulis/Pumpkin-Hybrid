use pumpkin_data::{
    Block,
    chunk::DoublePerlinNoiseParameters,
    noise_router::{
        Axis, BaseMultiNoiseRouter, BaseNoiseFunctionComponent as Component, BaseNoiseRouter,
        BaseNoiseRouters, BaseSurfaceEstimator, BaseVeinRouter, BinaryData, BinaryOperation,
        ClampData, DistanceMetric, DistanceToPointData, GradientData, NoiseData, RangeChoiceData,
        ShiftedNoiseData, SplinePoint, SplineRepr, Tiling, UnaryData, UnaryOperation, WrapperType,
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
    CustomNoiseSettings, SurfaceRules, install_custom_noise, install_surface_overrides,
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
            let default_block =
                Block::from_name(definition.default_block.name()).ok_or_else(|| {
                    format!(
                        "bloque base desconocido {}",
                        definition.default_block.name()
                    )
                })?;
            let default_fluid = Block::from_name(definition.default_fluid.name())
                .filter(|block| {
                    [Block::AIR.id, Block::WATER.id, Block::LAVA.id].contains(&block.id)
                })
                .ok_or_else(|| {
                    format!(
                        "fluido base fuera del contrato {}",
                        definition.default_fluid.name()
                    )
                })?;
            let (router, surface_rule) = lower_router(router, &parameters, &surface_overrides)?;
            Ok((
                CustomNoiseSettings {
                    settings: NoiseSettings {
                        aquifers_enabled: false,
                        ore_veins_enabled: false,
                        legacy_random_source: definition.legacy_random_source,
                        sea_level: definition.sea_level,
                        default_block: default_block.default_state,
                        default_fluid: default_fluid.default_state,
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
) -> Result<(BaseNoiseRouters, SurfaceRules<'static>)> {
    let material = super::material::lower(router.material, parameters, overrides)?;
    let zero = router.terrain.len();
    router.terrain.push(DensityNode::Constant(0.0));
    let [temperature, vegetation, continents, erosion, depth, ridges] = router.climate_outputs;
    let router = BaseNoiseRouters {
        noise: BaseNoiseRouter {
            full_component_stack: lower_stack(router.terrain, parameters),
            barrier_noise: zero,
            fluid_level_floodedness_noise: zero,
            fluid_level_spread_noise: zero,
            lava_noise: zero,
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
    Ok((router, material))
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
                    },
                })),
            },
            DensityNode::Unary(op, input_index) => Component::Unary {
                input_index,
                data: Box::leak(Box::new(UnaryData {
                    operation: match op {
                        Unary::Abs => UnaryOperation::Abs,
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
                let noise_id = parameters[id.as_str()];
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
    use pumpkin_util::world_seed::Seed;
    use pumpkin_world::{
        ProtoChunk,
        generation::generator::{VanillaGenerator, WorldGenerator},
    };
    use serde_json::json;

    #[test]
    fn named_density_changes_generated_blocks_and_tracks_transitive_resources() {
        let mut registry = NoiseRegistry::default();
        let settings =
            serde_json::from_value::<pumpkin_hybrid_compat::worldgen::NoiseSettings>(json!({
                "sea_level": 0,
                "default_block": {"id": "minecraft:end_stone"},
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
        assert_eq!(
            chunk.get_block_state_raw(8, 47, 8),
            Block::END_STONE.default_state.id
        );
        assert_eq!(
            chunk.get_block_state_raw(8, 48, 8),
            Block::AIR.default_state.id
        );
    }
}

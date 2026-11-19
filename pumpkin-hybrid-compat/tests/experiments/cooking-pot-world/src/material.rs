use pumpkin_data::{
    Block, BlockState, Property, biome_registry,
    chunk::DoublePerlinNoiseParameters,
    material_rule::{
        BiomeMaterialCondition, BlockMaterialRule, ConditionMaterialRule, MaterialCondition,
        MaterialRule, NoiseThresholdMaterialCondition, SequenceMaterialRule,
        StoneDepthMaterialCondition,
    },
};
use pumpkin_hybrid_compat::{
    Result,
    worldgen::{
        CompiledMaterial, MaterialBlock, MaterialCondition as Condition, MaterialRule as Rule,
        SurfaceType,
    },
};
use pumpkin_util::math::vertical_surface_type::VerticalSurfaceType;
use std::collections::BTreeMap;

pub(super) fn lower(
    material: CompiledMaterial,
    parameters: &BTreeMap<&str, DoublePerlinNoiseParameters>,
) -> Result<&'static MaterialRule> {
    match material {
        CompiledMaterial::Builtin(name) => MaterialRule::from_name(&name)
            .ok_or_else(|| format!("regla de material desconocida {name}").into()),
        CompiledMaterial::Custom(rule) => Ok(Box::leak(Box::new(lower_rule(rule, parameters)?))),
    }
}

fn lower_rule(
    rule: Rule,
    parameters: &BTreeMap<&str, DoublePerlinNoiseParameters>,
) -> Result<MaterialRule> {
    Ok(match rule {
        Rule::Block(block) => MaterialRule::Block(BlockMaterialRule {
            result_state: block_state(block)?,
        }),
        Rule::Sequence(rules) => MaterialRule::Sequence(SequenceMaterialRule {
            sequence: rules
                .into_iter()
                .map(|rule| lower_rule(rule, parameters))
                .collect::<Result<Vec<_>>>()?
                .leak(),
        }),
        Rule::Condition(condition, then_run) => MaterialRule::Condition(ConditionMaterialRule {
            if_true: lower_condition(condition, parameters)?,
            then_run: Box::leak(Box::new(lower_rule(*then_run, parameters)?)),
        }),
    })
}

fn lower_condition(
    condition: Condition,
    parameters: &BTreeMap<&str, DoublePerlinNoiseParameters>,
) -> Result<MaterialCondition> {
    Ok(match condition {
        Condition::Biome { biome_is } => MaterialCondition::Biome(BiomeMaterialCondition {
            biome_is: biome_is
                .iter()
                .map(|id| {
                    biome_registry::by_name(id)
                        .ok_or_else(|| format!("bioma de material desconocido {id}").into())
                })
                .collect::<Result<Vec<_>>>()?
                .leak(),
        }),
        Condition::NoiseThreshold {
            noise,
            min_threshold,
            max_threshold,
        } => MaterialCondition::NoiseThreshold(NoiseThresholdMaterialCondition {
            noise: parameters[noise.as_str()],
            min_threshold,
            max_threshold,
        }),
        Condition::StoneDepth {
            offset,
            add_surface_depth,
            secondary_depth_range,
            surface_type,
        } => MaterialCondition::StoneDepth(StoneDepthMaterialCondition {
            offset: i32::from(offset),
            add_surface_depth,
            secondary_depth_range: i32::from(secondary_depth_range),
            surface_type: match surface_type {
                SurfaceType::Floor => VerticalSurfaceType::Floor,
                SurfaceType::Ceiling => VerticalSurfaceType::Ceiling,
            },
        }),
    })
}

pub(super) fn block_state(source: MaterialBlock) -> Result<&'static BlockState> {
    let (name, properties) = match source {
        MaterialBlock::Name(name) => (name, BTreeMap::new()),
        MaterialBlock::State { id, properties } => (id, properties),
    };
    let block =
        Block::from_name(&name).ok_or_else(|| format!("bloque de material desconocido {name}"))?;
    if properties.is_empty() {
        return Ok(block.default_state);
    }
    let requested = properties
        .iter()
        .map(|(key, value)| {
            Property::from_str_pair(key, value).ok_or_else(|| {
                format!("{name}: propiedad de material inválida {key}={value}").into()
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let state_id = block.from_properties(&requested).to_state_id(block);
    let resolved = block
        .properties(state_id)
        .map(|values| values.to_props())
        .unwrap_or_default();
    if !requested.iter().all(|value| resolved.contains(value)) {
        return Err(format!("{name}: propiedades de material fuera del estado del bloque").into());
    }
    Ok(BlockState::from_id(state_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_a_non_default_material_state_and_rejects_unknown_values() {
        let state = |axis: &str| MaterialBlock::State {
            id: "minecraft:basalt".into(),
            properties: [("axis".into(), axis.into())].into(),
        };
        let horizontal = block_state(state("x")).unwrap();
        assert_ne!(horizontal.id, Block::BASALT.default_state.id);
        let properties = Block::BASALT.properties(horizontal.id).unwrap().to_props();
        assert!(properties.contains(&Property::from_str_pair("axis", "x").unwrap()));
        let error = block_state(state("diagonal")).unwrap_err();
        assert!(error.to_string().contains("axis=diagonal"), "{error}");
    }
}

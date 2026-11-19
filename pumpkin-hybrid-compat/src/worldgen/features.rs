use super::{
    MaterialBlock,
    density::resource_id,
    fabric::{Placement, validate_placement},
};
use crate::Result;
use pumpkin_util::math::{
    int_provider::{IntProvider, NormalIntProvider},
    pool::Weighted,
    vertical_surface_type::VerticalSurfaceType,
};
use serde::Deserialize;

pub struct FabricConfiguredFeature {
    pub definition: FeatureDefinition,
    pub fingerprint: String,
}

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum FeatureDefinition {
    #[serde(rename = "minecraft:chorus_plant", alias = "chorus_plant")]
    ChorusPlant {},
    #[serde(rename = "minecraft:no_op", alias = "no_op")]
    NoOp {},
    #[serde(rename = "minecraft:simple_block", alias = "simple_block")]
    SimpleBlock {
        to_place: StateProvider,
        schedule_tick: Option<bool>,
    },
    #[serde(rename = "minecraft:block_column", alias = "block_column")]
    BlockColumn {
        layers: Vec<ColumnLayer>,
        direction: ColumnDirection,
        allowed_placement: FeaturePredicate,
        prioritize_tip: bool,
    },
    #[serde(rename = "minecraft:vegetation_patch", alias = "vegetation_patch")]
    VegetationPatch {
        replaceable: BlockSet,
        ground_state: StateProvider,
        vegetation_feature: PlacedDefinition,
        surface: VerticalSurfaceType,
        depth: IntProvider,
        extra_bottom_block_chance: f32,
        vertical_range: u16,
        vegetation_chance: f32,
        xz_radius: IntProvider,
        extra_edge_column_chance: f32,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlacedDefinition {
    pub feature: FeatureSource,
    pub placement: Vec<Placement>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub enum FeatureSource {
    Named(String),
    Inline(Box<FeatureDefinition>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColumnLayer {
    pub height: IntProvider,
    pub provider: StateProvider,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColumnDirection {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum StateProvider {
    #[serde(rename = "minecraft:simple", alias = "simple")]
    Simple { state: MaterialBlock },
    #[serde(rename = "minecraft:weighted", alias = "weighted")]
    Weighted {
        entries: Vec<Weighted<MaterialBlock>>,
    },
}

#[derive(Clone, Deserialize)]
#[serde(untagged)]
pub enum BlockSet {
    One(String),
    Many(Vec<String>),
}

#[derive(Clone, Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum FeaturePredicate {
    #[serde(rename = "minecraft:true", alias = "true")]
    True {},
    #[serde(rename = "minecraft:matching_blocks", alias = "matching_blocks")]
    MatchingBlocks {
        #[serde(default)]
        offset: [i32; 3],
        blocks: BlockSet,
    },
    #[serde(rename = "minecraft:matching_block_tag", alias = "matching_block_tag")]
    MatchingBlockTag {
        #[serde(default)]
        offset: [i32; 3],
        tag: String,
    },
}

impl BlockSet {
    fn validate(&mut self) -> Result<()> {
        match self {
            Self::One(id) if id.starts_with('#') => *id = format!("#{}", resource_id(&id[1..])?),
            Self::One(id) => *id = resource_id(id)?,
            Self::Many(ids) => {
                for id in ids {
                    *id = resource_id(id)?;
                }
            }
        }
        Ok(())
    }
}

impl FeaturePredicate {
    pub(super) fn validate(&mut self) -> Result<()> {
        let offset = match self {
            Self::True {} => return Ok(()),
            Self::MatchingBlocks { offset, blocks } => {
                blocks.validate()?;
                offset
            }
            Self::MatchingBlockTag { offset, tag } => {
                *tag = resource_id(tag.strip_prefix('#').unwrap_or(tag))?;
                offset
            }
        };
        if offset
            .iter()
            .any(|coordinate| !(-16..=16).contains(coordinate))
        {
            return Err("offset de bloque fuera del rango -16..=16".into());
        }
        Ok(())
    }
}

fn validate_weights(weights: impl Iterator<Item = i32>) -> Result<()> {
    let mut sum = 0i32;
    for weight in weights {
        sum = sum
            .checked_add(weight)
            .filter(|_| weight >= 0)
            .ok_or("weight negativo o suma de pesos fuera del rango de Java")?;
    }
    if sum == 0 {
        return Err("weight: se requiere una suma positiva".into());
    }
    Ok(())
}

fn bounds(provider: &IntProvider, field: &str, min: i32, max: i32) -> Result<()> {
    match provider {
        IntProvider::Constant(_)
        | IntProvider::Object(NormalIntProvider::Constant(_) | NormalIntProvider::Uniform(_)) => {}
        IntProvider::Object(NormalIntProvider::WeightedList(list)) => {
            validate_weights(list.distribution.iter().map(|entry| entry.weight))?;
            for entry in &list.distribution {
                bounds(&entry.data, field, min, max)?;
            }
        }
        _ => return Err(format!("{field}: proveedor de enteros fuera del contrato").into()),
    }
    let lower = provider.get_min();
    let upper = provider.get_max();
    if lower < min || upper > max || upper < lower {
        return Err(format!("{field}: rango fuera de {min}..={max}").into());
    }
    Ok(())
}

impl StateProvider {
    fn validate(&self) -> Result<()> {
        if let Self::Weighted { entries } = self {
            validate_weights(entries.iter().map(|entry| entry.weight))?;
        }
        Ok(())
    }
}

impl PlacedDefinition {
    pub(super) fn validate(&mut self) -> Result<()> {
        validate_placement(&mut self.placement)?;
        match &mut self.feature {
            FeatureSource::Named(id) => *id = resource_id(id)?,
            FeatureSource::Inline(definition) => definition.validate()?,
        }
        Ok(())
    }

    pub fn referenced_feature(&self) -> Option<&str> {
        match &self.feature {
            FeatureSource::Named(id) => Some(id),
            FeatureSource::Inline(definition) => definition.referenced_feature(),
        }
    }
}

impl FeatureDefinition {
    pub(super) fn validate(&mut self) -> Result<()> {
        match self {
            Self::ChorusPlant {} | Self::NoOp {} => {}
            Self::SimpleBlock { to_place, .. } => to_place.validate()?,
            Self::BlockColumn {
                layers,
                allowed_placement,
                ..
            } => {
                allowed_placement.validate()?;
                if layers.is_empty() {
                    return Err("layers requiere al menos una capa".into());
                }
                let mut height = 0;
                for layer in layers {
                    bounds(&layer.height, "height", 0, 256)?;
                    height += layer.height.get_max();
                    if height > 256 {
                        return Err("layers supera 256 bloques de altura".into());
                    }
                    layer.provider.validate()?;
                }
            }
            Self::VegetationPatch {
                replaceable,
                ground_state,
                vegetation_feature,
                depth,
                xz_radius,
                vertical_range,
                extra_bottom_block_chance,
                vegetation_chance,
                extra_edge_column_chance,
                ..
            } => {
                for probability in [
                    extra_bottom_block_chance,
                    vegetation_chance,
                    extra_edge_column_chance,
                ] {
                    if !(0.0..=1.0).contains(probability) {
                        return Err("vegetation_patch: probabilidad fuera de 0..=1".into());
                    }
                }
                if !(1..=256).contains(vertical_range) {
                    return Err("vertical_range fuera de 1..=256".into());
                }
                replaceable.validate()?;
                ground_state.validate()?;
                bounds(depth, "depth", 1, 128)?;
                bounds(xz_radius, "xz_radius", 0, 15)?;
                vegetation_feature.validate()?;
            }
        }
        Ok(())
    }

    pub fn referenced_feature(&self) -> Option<&str> {
        match self {
            Self::VegetationPatch {
                vegetation_feature, ..
            } => vegetation_feature.referenced_feature(),
            _ => None,
        }
    }
}

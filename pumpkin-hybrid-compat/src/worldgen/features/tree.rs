use super::{StateProvider, bounds};
use crate::Result;
use pumpkin_util::math::int_provider::IntProvider;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TreeDefinition {
    pub trunk_provider: StateProvider,
    pub trunk_placer: TrunkDefinition,
    pub foliage_provider: StateProvider,
    pub foliage_placer: FoliageDefinition,
    pub minimum_size: MinimumSize,
    pub ignore_vines: bool,
    pub decorators: Vec<Decorator>,
    pub below_trunk_provider: StateProvider,
}

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum TrunkDefinition {
    #[serde(
        rename = "minecraft:straight_trunk_placer",
        alias = "straight_trunk_placer"
    )]
    Straight(TrunkHeight),
    #[serde(rename = "minecraft:giant_trunk_placer", alias = "giant_trunk_placer")]
    Giant(TrunkHeight),
    #[serde(
        rename = "minecraft:forking_trunk_placer",
        alias = "forking_trunk_placer"
    )]
    Forking(TrunkHeight),
    #[serde(
        rename = "minecraft:bending_trunk_placer",
        alias = "bending_trunk_placer"
    )]
    Bending {
        base_height: u8,
        height_rand_a: u8,
        height_rand_b: u8,
        #[serde(default = "one")]
        min_height_for_leaves: u32,
        bend_length: IntProvider,
    },
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrunkHeight {
    pub base_height: u8,
    pub height_rand_a: u8,
    pub height_rand_b: u8,
}

impl TrunkDefinition {
    pub fn heights(&self) -> TrunkHeight {
        match self {
            Self::Straight(heights) | Self::Giant(heights) | Self::Forking(heights) => *heights,
            Self::Bending {
                base_height,
                height_rand_a,
                height_rand_b,
                ..
            } => TrunkHeight {
                base_height: *base_height,
                height_rand_a: *height_rand_a,
                height_rand_b: *height_rand_b,
            },
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum FoliageDefinition {
    #[serde(
        rename = "minecraft:bush_foliage_placer",
        alias = "bush_foliage_placer"
    )]
    Bush {
        radius: IntProvider,
        offset: IntProvider,
        height: u8,
    },
    #[serde(
        rename = "minecraft:pine_foliage_placer",
        alias = "pine_foliage_placer"
    )]
    Pine {
        radius: IntProvider,
        offset: IntProvider,
        height: IntProvider,
    },
    #[serde(
        rename = "minecraft:acacia_foliage_placer",
        alias = "acacia_foliage_placer"
    )]
    Acacia {
        radius: IntProvider,
        offset: IntProvider,
    },
}

impl FoliageDefinition {
    pub fn size(&self) -> (&IntProvider, &IntProvider) {
        match self {
            Self::Bush { radius, offset, .. }
            | Self::Pine { radius, offset, .. }
            | Self::Acacia { radius, offset } => (radius, offset),
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum MinimumSize {
    #[serde(
        rename = "minecraft:two_layers_feature_size",
        alias = "two_layers_feature_size"
    )]
    TwoLayers {
        #[serde(default = "one")]
        limit: u8,
        #[serde(default)]
        lower_size: u8,
        #[serde(default = "one")]
        upper_size: u8,
        min_clipped_height: Option<u8>,
    },
}

fn one<T: From<u8>>() -> T {
    1.into()
}

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum Decorator {
    #[serde(rename = "minecraft:pale_moss", alias = "pale_moss")]
    PaleMoss {
        ground_probability: f32,
        trunk_probability: f32,
        leaves_probability: f32,
    },
}

impl TreeDefinition {
    pub(super) fn validate(&mut self) -> Result<()> {
        if !matches!(self.trunk_provider, StateProvider::Simple { .. }) {
            return Err("tree: trunk_provider requiere un estado simple".into());
        }
        if matches!(self.foliage_provider, StateProvider::RuleBased { .. }) {
            return Err("tree: foliage_provider requiere un proveedor sin reglas de bloque".into());
        }
        self.foliage_provider.validate()?;
        self.below_trunk_provider.validate()?;
        let heights = self.trunk_placer.heights();
        for (name, value, max) in [
            ("base_height", heights.base_height, 32),
            ("height_rand_a", heights.height_rand_a, 24),
            ("height_rand_b", heights.height_rand_b, 24),
        ] {
            if value > max {
                return Err(format!("tree: {name} supera {max}").into());
            }
        }
        if let TrunkDefinition::Bending {
            min_height_for_leaves,
            bend_length,
            ..
        } = &self.trunk_placer
        {
            if !(1..=i32::MAX as u32).contains(min_height_for_leaves) {
                return Err("tree: min_height_for_leaves requiere un entero positivo".into());
            }
            bounds(bend_length, "bend_length", 1, 64)?;
        }
        let (radius, offset) = self.foliage_placer.size();
        bounds(radius, "radius", 0, 16)?;
        bounds(offset, "offset", 0, 16)?;
        match &self.foliage_placer {
            FoliageDefinition::Pine { height, .. } => bounds(height, "height", 0, 24)?,
            FoliageDefinition::Bush { height, .. } if *height > 32 => {
                return Err("tree: height del follaje de arbusto supera 32".into());
            }
            _ => {}
        }
        let MinimumSize::TwoLayers {
            limit,
            lower_size,
            upper_size,
            min_clipped_height,
        } = self.minimum_size;
        if limit > 81
            || lower_size > 16
            || upper_size > 16
            || min_clipped_height.is_some_and(|h| h > 80)
        {
            return Err("tree: minimum_size fuera del rango de Minecraft".into());
        }
        for &Decorator::PaleMoss {
            ground_probability,
            trunk_probability,
            leaves_probability,
        } in &self.decorators
        {
            if ground_probability != 0.0 {
                return Err("tree: pale_moss requiere ground_probability igual a cero".into());
            }
            if !(0.0..=1.0).contains(&trunk_probability)
                || !(0.0..=1.0).contains(&leaves_probability)
            {
                return Err("tree: pale_moss requiere probabilidades dentro de 0..=1".into());
            }
        }
        Ok(())
    }
}

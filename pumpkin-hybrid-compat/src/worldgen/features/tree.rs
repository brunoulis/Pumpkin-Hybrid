use super::{BlockSet, StateProvider, bounds};
use crate::Result;
use pumpkin_util::math::int_provider::IntProvider;
use serde::Deserialize;

/// Every field of 26.3's `TreeFeature` codec. Like that record codec, other fields (such as
/// 1.20's `force_dirt`) are ignored.
#[derive(Deserialize)]
pub struct TreeDefinition {
    pub trunk_provider: StateProvider,
    pub trunk_placer: TrunkDefinition,
    pub foliage_provider: StateProvider,
    pub foliage_placer: FoliageDefinition,
    pub minimum_size: MinimumSize,
    pub ignore_vines: bool,
    pub decorators: Vec<Decorator>,
    pub below_trunk_provider: StateProvider,
    pub root_placer: Option<Box<RootDefinition>>,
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
    #[serde(rename = "minecraft:fancy_trunk_placer", alias = "fancy_trunk_placer")]
    Fancy(TrunkHeight),
    #[serde(
        rename = "minecraft:dark_oak_trunk_placer",
        alias = "dark_oak_trunk_placer"
    )]
    DarkOak(TrunkHeight),
    /// Repurposed Structures' trunk, which the engine places as its own.
    #[serde(rename = "repurposed_structures:thick_pale_oak_trunk_placer")]
    ThickPaleOak(TrunkHeight),
    #[serde(
        rename = "minecraft:poplar_trunk_placer",
        alias = "poplar_trunk_placer"
    )]
    Poplar {
        base_height: u8,
        height_rand_a: u8,
        height_rand_b: u8,
        trunk_height_above_branches: IntProvider,
        branch_amount: IntProvider,
    },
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
    #[serde(
        rename = "minecraft:cherry_trunk_placer",
        alias = "cherry_trunk_placer"
    )]
    Cherry {
        base_height: u8,
        height_rand_a: u8,
        height_rand_b: u8,
        branch_count: IntProvider,
        branch_horizontal_length: IntProvider,
        branch_start_offset_from_top: BranchStartOffset,
        branch_end_offset_from_top: IntProvider,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BranchStartOffset {
    pub min_inclusive: i32,
    pub max_inclusive: i32,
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
            Self::Straight(heights)
            | Self::Giant(heights)
            | Self::Forking(heights)
            | Self::Fancy(heights)
            | Self::DarkOak(heights)
            | Self::ThickPaleOak(heights) => *heights,
            Self::Bending {
                base_height,
                height_rand_a,
                height_rand_b,
                ..
            }
            | Self::Cherry {
                base_height,
                height_rand_a,
                height_rand_b,
                ..
            }
            | Self::Poplar {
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
        rename = "minecraft:blob_foliage_placer",
        alias = "blob_foliage_placer"
    )]
    Blob {
        radius: IntProvider,
        offset: IntProvider,
        height: u8,
    },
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
        rename = "minecraft:fancy_foliage_placer",
        alias = "fancy_foliage_placer"
    )]
    Fancy {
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
        rename = "minecraft:spruce_foliage_placer",
        alias = "spruce_foliage_placer"
    )]
    Spruce {
        radius: IntProvider,
        offset: IntProvider,
        trunk_height: IntProvider,
    },
    #[serde(
        rename = "minecraft:acacia_foliage_placer",
        alias = "acacia_foliage_placer"
    )]
    Acacia {
        radius: IntProvider,
        offset: IntProvider,
    },
    #[serde(
        rename = "minecraft:dark_oak_foliage_placer",
        alias = "dark_oak_foliage_placer"
    )]
    DarkOak {
        radius: IntProvider,
        offset: IntProvider,
    },
    #[serde(
        rename = "minecraft:mega_pine_foliage_placer",
        alias = "mega_pine_foliage_placer"
    )]
    MegaPine {
        radius: IntProvider,
        offset: IntProvider,
        crown_height: IntProvider,
    },
    #[serde(
        rename = "minecraft:cherry_foliage_placer",
        alias = "cherry_foliage_placer"
    )]
    Cherry {
        radius: IntProvider,
        offset: IntProvider,
        height: IntProvider,
        wide_bottom_layer_hole_chance: f32,
        corner_hole_chance: f32,
        hanging_leaves_chance: f32,
        hanging_leaves_extension_chance: f32,
    },
    #[serde(
        rename = "minecraft:poplar_foliage_placer",
        alias = "poplar_foliage_placer"
    )]
    Poplar {
        radius: IntProvider,
        offset: IntProvider,
        height: IntProvider,
        side_hole_chance: f32,
    },
    #[serde(
        rename = "minecraft:random_spread_foliage_placer",
        alias = "random_spread_foliage_placer"
    )]
    RandomSpread {
        radius: IntProvider,
        offset: IntProvider,
        foliage_height: IntProvider,
        leaf_placement_attempts: i32,
    },
}

impl FoliageDefinition {
    pub fn size(&self) -> (&IntProvider, &IntProvider) {
        match self {
            Self::Blob { radius, offset, .. }
            | Self::Bush { radius, offset, .. }
            | Self::Fancy { radius, offset, .. }
            | Self::Pine { radius, offset, .. }
            | Self::Spruce { radius, offset, .. }
            | Self::Acacia { radius, offset }
            | Self::DarkOak { radius, offset }
            | Self::MegaPine { radius, offset, .. }
            | Self::Cherry { radius, offset, .. }
            | Self::Poplar { radius, offset, .. }
            | Self::RandomSpread { radius, offset, .. } => (radius, offset),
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
    #[serde(
        rename = "minecraft:three_layers_feature_size",
        alias = "three_layers_feature_size"
    )]
    ThreeLayers {
        #[serde(default = "one")]
        limit: u8,
        #[serde(default = "one")]
        upper_limit: u8,
        #[serde(default)]
        lower_size: u8,
        #[serde(default = "one")]
        middle_size: u8,
        #[serde(default = "one")]
        upper_size: u8,
        min_clipped_height: Option<u8>,
    },
}

fn one<T: From<u8>>() -> T {
    1.into()
}

fn two() -> u8 {
    2
}

fn place_on_ground_tries() -> u16 {
    128
}

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum Decorator {
    /// Vanilla reads it with `MapCodec.unit`, which ignores every other field.
    #[serde(rename = "minecraft:trunk_vine", alias = "trunk_vine")]
    TrunkVine(serde::de::IgnoredAny),
    #[serde(rename = "minecraft:leave_vine", alias = "leave_vine")]
    LeaveVine { probability: f32 },
    #[serde(rename = "minecraft:cocoa", alias = "cocoa")]
    Cocoa { probability: f32 },
    #[serde(rename = "minecraft:beehive", alias = "beehive")]
    Beehive { probability: f32 },
    #[serde(rename = "minecraft:creaking_heart", alias = "creaking_heart")]
    CreakingHeart { probability: f32 },
    #[serde(rename = "minecraft:alter_ground", alias = "alter_ground")]
    AlterGround { provider: StateProvider },
    #[serde(rename = "minecraft:attached_to_logs", alias = "attached_to_logs")]
    AttachedToLogs {
        probability: f32,
        block_provider: StateProvider,
        directions: Vec<AttachmentDirection>,
    },
    #[serde(rename = "minecraft:place_on_ground", alias = "place_on_ground")]
    PlaceOnGround {
        #[serde(default = "place_on_ground_tries")]
        tries: u16,
        #[serde(default = "two")]
        radius: u8,
        #[serde(default = "one")]
        height: u8,
        block_state_provider: StateProvider,
    },
    #[serde(rename = "minecraft:pale_moss", alias = "pale_moss")]
    PaleMoss {
        ground_probability: f32,
        trunk_probability: f32,
        leaves_probability: f32,
    },
    #[serde(rename = "minecraft:shelf_mushroom", alias = "shelf_mushroom")]
    ShelfMushroom { probability: f32 },
    #[serde(rename = "minecraft:attached_to_leaves", alias = "attached_to_leaves")]
    AttachedToLeaves {
        probability: f32,
        exclusion_radius_xz: u8,
        exclusion_radius_y: u8,
        required_empty_blocks: u8,
        block_provider: StateProvider,
        directions: Vec<AttachmentDirection>,
    },
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AttachmentDirection {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum RootDefinition {
    #[serde(
        rename = "minecraft:mangrove_root_placer",
        alias = "mangrove_root_placer"
    )]
    Mangrove {
        trunk_offset_y: IntProvider,
        root_provider: StateProvider,
        above_root_placement: Option<AboveRootDefinition>,
        mangrove_root_placement: MangroveRootDefinition,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AboveRootDefinition {
    pub above_root_provider: StateProvider,
    pub above_root_placement_chance: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MangroveRootDefinition {
    pub can_grow_through: BlockSet,
    pub muddy_roots_in: BlockSet,
    pub muddy_roots_provider: StateProvider,
    pub max_root_width: u8,
    pub max_root_length: u8,
    pub random_skew_chance: f32,
}

fn probability(name: &str, value: f32) -> Result<()> {
    if !(0.0..=1.0).contains(&value) {
        return Err(format!("tree: {name} requiere una probabilidad dentro de 0..=1").into());
    }
    Ok(())
}

impl TreeDefinition {
    pub(super) fn validate(&mut self) -> Result<()> {
        self.trunk_provider.validate()?;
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
        if let TrunkDefinition::Cherry {
            branch_count,
            branch_horizontal_length,
            branch_start_offset_from_top: start,
            branch_end_offset_from_top,
            ..
        } = &self.trunk_placer
        {
            bounds(branch_count, "branch_count", 1, 3)?;
            bounds(branch_horizontal_length, "branch_horizontal_length", 2, 16)?;
            if !(-16..=0).contains(&start.min_inclusive)
                || !(-16..=0).contains(&start.max_inclusive)
                || start.min_inclusive >= start.max_inclusive
            {
                return Err(
                    "branch_start_offset_from_top requiere dos o más valores en -16..=0".into(),
                );
            }
            bounds(
                branch_end_offset_from_top,
                "branch_end_offset_from_top",
                -16,
                16,
            )?;
        }
        if let TrunkDefinition::Poplar {
            trunk_height_above_branches,
            branch_amount,
            ..
        } = &self.trunk_placer
        {
            bounds(
                trunk_height_above_branches,
                "trunk_height_above_branches",
                0,
                32,
            )?;
            bounds(branch_amount, "branch_amount", 0, 4)?;
        }
        let (radius, offset) = self.foliage_placer.size();
        bounds(radius, "radius", 0, 16)?;
        bounds(offset, "offset", 0, 16)?;
        match &self.foliage_placer {
            FoliageDefinition::Pine { height, .. } => bounds(height, "height", 0, 24)?,
            FoliageDefinition::Spruce { trunk_height, .. } => {
                bounds(trunk_height, "trunk_height", 0, 24)?;
            }
            FoliageDefinition::MegaPine { crown_height, .. } => {
                bounds(crown_height, "crown_height", 0, 24)?;
            }
            FoliageDefinition::Cherry {
                height,
                wide_bottom_layer_hole_chance,
                corner_hole_chance,
                hanging_leaves_chance,
                hanging_leaves_extension_chance,
                ..
            } => {
                bounds(height, "height", 4, 16)?;
                for (name, chance) in [
                    (
                        "wide_bottom_layer_hole_chance",
                        wide_bottom_layer_hole_chance,
                    ),
                    ("corner_hole_chance", corner_hole_chance),
                    ("hanging_leaves_chance", hanging_leaves_chance),
                    (
                        "hanging_leaves_extension_chance",
                        hanging_leaves_extension_chance,
                    ),
                ] {
                    probability(name, *chance)?;
                }
            }
            FoliageDefinition::Poplar {
                height,
                side_hole_chance,
                ..
            } => {
                bounds(height, "height", 0, 24)?;
                probability("side_hole_chance", *side_hole_chance)?;
            }
            FoliageDefinition::RandomSpread {
                foliage_height,
                leaf_placement_attempts,
                ..
            } => {
                bounds(foliage_height, "foliage_height", 1, 512)?;
                if !(0..=256).contains(leaf_placement_attempts) {
                    return Err("tree: leaf_placement_attempts fuera de 0..=256".into());
                }
            }
            FoliageDefinition::Blob { height, .. } if *height > 16 => {
                return Err("tree: height de blob_foliage_placer supera 16".into());
            }
            FoliageDefinition::Fancy { height, .. } if *height > 16 => {
                return Err("tree: height del follaje fancy supera 16".into());
            }
            FoliageDefinition::Bush { height, .. } if *height > 32 => {
                return Err("tree: height del follaje de arbusto supera 32".into());
            }
            _ => {}
        }
        let in_range = match self.minimum_size {
            MinimumSize::TwoLayers {
                limit,
                lower_size,
                upper_size,
                min_clipped_height,
            } => {
                limit <= 81
                    && lower_size <= 16
                    && upper_size <= 16
                    && min_clipped_height.is_none_or(|h| h <= 80)
            }
            MinimumSize::ThreeLayers {
                limit,
                upper_limit,
                lower_size,
                middle_size,
                upper_size,
                min_clipped_height,
            } => {
                limit <= 80
                    && upper_limit <= 80
                    && lower_size <= 16
                    && middle_size <= 16
                    && upper_size <= 16
                    && min_clipped_height.is_none_or(|h| h <= 80)
            }
        };
        if !in_range {
            return Err("tree: minimum_size fuera del rango de Minecraft".into());
        }
        validate_decorators(&mut self.decorators)?;
        if let Some(RootDefinition::Mangrove {
            trunk_offset_y,
            root_provider,
            above_root_placement,
            mangrove_root_placement: roots,
        }) = self.root_placer.as_deref_mut()
        {
            bounds(trunk_offset_y, "trunk_offset_y", 0, 16)?;
            if !(1..=12).contains(&roots.max_root_width)
                || !(1..=64).contains(&roots.max_root_length)
            {
                return Err(
                    "tree: mangrove_root_placement fuera del contrato de ancho o largo".into(),
                );
            }
            probability(
                "mangrove_root_placement.random_skew_chance",
                roots.random_skew_chance,
            )?;
            roots.can_grow_through.validate()?;
            roots.muddy_roots_in.validate()?;
            roots.muddy_roots_provider.validate()?;
            root_provider.validate()?;
            if let Some(above) = above_root_placement {
                probability("above_root_placement", above.above_root_placement_chance)?;
                above.above_root_provider.validate()?;
            }
        }
        Ok(())
    }
}

/// Validates tree decorators as vanilla `TreeDecorator.CODEC` bounds them.
pub(crate) fn validate_decorators(decorators: &mut [Decorator]) -> Result<()> {
    for decorator in decorators {
        match decorator {
            Decorator::TrunkVine(_) => {}
            Decorator::LeaveVine {
                probability: chance,
            }
            | Decorator::Cocoa {
                probability: chance,
            }
            | Decorator::Beehive {
                probability: chance,
            }
            | Decorator::CreakingHeart {
                probability: chance,
            } => probability("decorator.probability", *chance)?,
            Decorator::AlterGround { provider } => provider.validate()?,
            Decorator::AttachedToLogs {
                probability: chance,
                block_provider,
                directions,
            } => {
                probability("attached_to_logs", *chance)?;
                if directions.is_empty() {
                    return Err("tree: attached_to_logs requiere direcciones".into());
                }
                block_provider.validate()?;
            }
            Decorator::PlaceOnGround {
                tries,
                radius,
                height,
                block_state_provider,
            } => {
                if *tries == 0 || *radius > 16 || *height > 16 {
                    return Err(
                        "tree: place_on_ground fuera del contrato de intentos o radios".into(),
                    );
                }
                block_state_provider.validate()?;
            }
            Decorator::PaleMoss {
                ground_probability,
                trunk_probability,
                leaves_probability,
            } => {
                probability("pale_moss.ground_probability", *ground_probability)?;
                probability("pale_moss.trunk_probability", *trunk_probability)?;
                probability("pale_moss.leaves_probability", *leaves_probability)?;
            }
            Decorator::ShelfMushroom {
                probability: chance,
            } => {
                probability("shelf_mushroom", *chance)?;
            }
            Decorator::AttachedToLeaves {
                probability: chance,
                exclusion_radius_xz,
                exclusion_radius_y,
                required_empty_blocks,
                block_provider,
                directions,
            } => {
                probability("attached_to_leaves", *chance)?;
                if *exclusion_radius_xz > 16
                    || *exclusion_radius_y > 16
                    || !(1..=16).contains(required_empty_blocks)
                    || directions.is_empty()
                {
                    return Err("tree: attached_to_leaves fuera del contrato de radios, huecos o direcciones".into());
                }
                block_provider.validate()?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_cherry_branches_and_fancy_foliage() {
        let branch = json!({
            "type":"minecraft:cherry_trunk_placer",
            "base_height":3,"height_rand_a":11,"height_rand_b":0,
            "branch_count":{"type":"minecraft:uniform","min_inclusive":2,"max_inclusive":3},
            "branch_horizontal_length":{"type":"minecraft:uniform","min_inclusive":4,"max_inclusive":7},
            "branch_start_offset_from_top":{"min_inclusive":-3,"max_inclusive":0},
            "branch_end_offset_from_top":{"type":"minecraft:uniform","min_inclusive":0,"max_inclusive":2}
        });
        let trunk: TrunkDefinition = serde_json::from_value(branch).unwrap();
        assert_eq!(trunk.heights().base_height, 3);
        let foliage: FoliageDefinition = serde_json::from_value(json!({
            "type":"minecraft:fancy_foliage_placer","height":4,"offset":4,"radius":2
        }))
        .unwrap();
        assert_eq!(foliage.size().0.get_max(), 2);
    }

    #[test]
    fn reads_blob_foliage_with_the_vanilla_soil_provider() {
        let mut tree: TreeDefinition = serde_json::from_value(json!({
            "trunk_provider":{"id":"minecraft:pale_oak_log"},
            "trunk_placer":{"type":"minecraft:straight_trunk_placer","base_height":4,"height_rand_a":2,"height_rand_b":0},
            "foliage_provider":{"id":"minecraft:oak_leaves"},
            "foliage_placer":{"type":"minecraft:blob_foliage_placer","radius":2,"offset":0,"height":3},
            "minimum_size":{"type":"minecraft:two_layers_feature_size"},
            "ignore_vines":true,"decorators":[],
            "below_trunk_provider":"minecraft:soil_beneath_tree"
        })).unwrap();
        tree.validate().unwrap();
        let provider = &tree.below_trunk_provider;
        assert!(
            matches!(provider, StateProvider::RuleBased { fallback: None, rules }
            if matches!(rules.as_slice(), [rule] if matches!(rule.if_true, super::super::FeaturePredicate::Not { .. })))
        );
    }

    #[test]
    fn reads_trunk_vine_decorator() {
        for name in ["minecraft:trunk_vine", "trunk_vine"] {
            assert!(matches!(
                serde_json::from_value::<Decorator>(json!({"type":name})).unwrap(),
                Decorator::TrunkVine(_)
            ));
        }
        assert!(matches!(
            serde_json::from_value::<Decorator>(
                json!({"type":"minecraft:trunk_vine","probability":0.5})
            )
            .unwrap(),
            Decorator::TrunkVine(_)
        ));
    }

    #[test]
    fn accepts_trees_with_shelf_mushrooms_hanging_foliage_and_mangrove_roots() {
        let source = json!({
            "trunk_provider":{"id":"minecraft:oak_log"},
            "trunk_placer":{"type":"minecraft:straight_trunk_placer","base_height":8,"height_rand_a":0,"height_rand_b":0},
            "foliage_provider":{"id":"minecraft:oak_leaves"},
            "foliage_placer":{"type":"minecraft:pine_foliage_placer","radius":1,"offset":0,"height":3},
            "minimum_size":{"type":"minecraft:two_layers_feature_size"},
            "ignore_vines":true,
            "below_trunk_provider":{"id":"minecraft:dirt"},
            "decorators":[
                {"type":"minecraft:shelf_mushroom","probability":1},
                {"type":"minecraft:attached_to_leaves","probability":1,"exclusion_radius_xz":1,
                 "exclusion_radius_y":3,"required_empty_blocks":1,
                 "block_provider":{"id":"minecraft:pale_hanging_moss"},"directions":["down"]}
            ],
            "root_placer":{"type":"minecraft:mangrove_root_placer","trunk_offset_y":1,
                "root_provider":{"id":"minecraft:mangrove_roots"},
                "mangrove_root_placement":{"max_root_width":3,"max_root_length":2,"random_skew_chance":0,
                    "can_grow_through":[],"muddy_roots_in":[],"muddy_roots_provider":{"id":"minecraft:muddy_mangrove_roots"}}}
        });
        let mut tree: TreeDefinition = serde_json::from_value(source.clone()).unwrap();
        tree.validate().unwrap();

        let mut invalid = source;
        invalid["decorators"][1]["directions"] = json!([]);
        let mut tree: TreeDefinition = serde_json::from_value(invalid).unwrap();
        assert!(tree.validate().is_err());
    }
}

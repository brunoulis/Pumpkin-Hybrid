use pumpkin_data::BlockDirection;
use pumpkin_hybrid_compat::{
    Result,
    worldgen::tree::{
        AttachmentDirection, Decorator, FoliageDefinition, MinimumSize, RootDefinition,
        TreeDefinition, TrunkDefinition,
    },
};
use pumpkin_util::math::int_provider::UniformIntProvider;
use pumpkin_world::generation::feature::{
    features::tree::{
        TreeFeature,
        decorator::{
            TreeDecorator, alter_ground::AlterGroundTreeDecorator,
            attached_to_leaves::AttachedToLeavesTreeDecorator,
            attached_to_logs::AttachedToLogsTreeDecorator, beehive::BeehiveTreeDecorator,
            cocoa::CocoaTreeDecorator, creaking_heart::CreakingHeartTreeDecorator,
            leave_vine::LeavesVineTreeDecorator, pale_moss::PaleMossTreeDecorator,
            place_on_ground::PlaceOnGroundTreeDecorator,
            shelf_mushroom::ShelfMushroomTreeDecorator, trunk_vine::TrunkVineTreeDecorator,
        },
        foliage::{
            FoliagePlacer, FoliageType, acacia::AcaciaFoliagePlacer, blob::BlobFoliagePlacer,
            bush::BushFoliagePlacer, cherry::CherryFoliagePlacer, dark_oak::DarkOakFoliagePlacer,
            fancy::LargeOakFoliagePlacer, mega_pine::MegaPineFoliagePlacer,
            pine::PineFoliagePlacer, poplar::PoplarFoliagePlacer,
        },
        root::{
            RootPlacer,
            mangrove::{AboveRootPlacement, MangroveRootPlacement, MangroveRootPlacer},
        },
        trunk::{
            TrunkPlacer, TrunkType, bending::BendingTrunkPlacer, cherry::CherryTrunkPlacer,
            dark_oak::DarkOakTrunkPlacer, fancy::FancyTrunkPlacer, forking::ForkingTrunkPlacer,
            giant::GiantTrunkPlacer, poplar::PoplarTrunkPlacer, straight::StraightTrunkPlacer,
        },
    },
    size::{FeatureSize, FeatureSizeType, TwoLayersFeatureSize},
};

use super::{block_ids, state_provider};

fn attach_direction(direction: AttachmentDirection) -> BlockDirection {
    match direction {
        AttachmentDirection::Down => BlockDirection::Down,
        AttachmentDirection::Up => BlockDirection::Up,
        AttachmentDirection::North => BlockDirection::North,
        AttachmentDirection::South => BlockDirection::South,
        AttachmentDirection::West => BlockDirection::West,
        AttachmentDirection::East => BlockDirection::East,
    }
}

pub(super) fn compile_decorator(
    decorator: &Decorator,
    sources: &mut String,
) -> Result<TreeDecorator> {
    Ok(match decorator {
        Decorator::TrunkVine(_) => TreeDecorator::TrunkVine(TrunkVineTreeDecorator),
        Decorator::LeaveVine { probability } => TreeDecorator::LeaveVine(LeavesVineTreeDecorator {
            probability: *probability,
        }),
        Decorator::Cocoa { probability } => TreeDecorator::Cocoa(CocoaTreeDecorator {
            probability: *probability,
        }),
        Decorator::Beehive { probability } => TreeDecorator::Beehive(BeehiveTreeDecorator {
            probability: *probability,
        }),
        Decorator::CreakingHeart { probability } => {
            TreeDecorator::CreakingHeart(CreakingHeartTreeDecorator {
                probability: *probability,
            })
        }
        Decorator::AlterGround { provider } => {
            TreeDecorator::AlterGround(AlterGroundTreeDecorator {
                provider: state_provider(provider, sources)?,
            })
        }
        Decorator::AttachedToLogs {
            probability,
            block_provider,
            directions,
        } => TreeDecorator::AttachedToLogs(AttachedToLogsTreeDecorator {
            probability: *probability,
            block_provider: state_provider(block_provider, sources)?,
            directions: directions.iter().copied().map(attach_direction).collect(),
        }),
        Decorator::PlaceOnGround {
            tries,
            radius,
            height,
            block_state_provider,
        } => TreeDecorator::PlaceOnGround(PlaceOnGroundTreeDecorator {
            tries: i32::from(*tries),
            radius: i32::from(*radius),
            height: i32::from(*height),
            block_state_provider: state_provider(block_state_provider, sources)?,
        }),
        Decorator::PaleMoss {
            ground_probability,
            trunk_probability,
            leaves_probability,
        } => TreeDecorator::PaleMoss(PaleMossTreeDecorator {
            ground_probability: *ground_probability,
            trunk_probability: *trunk_probability,
            leaves_probability: *leaves_probability,
        }),
        Decorator::ShelfMushroom { probability } => {
            TreeDecorator::ShelfMushroom(ShelfMushroomTreeDecorator {
                probability: *probability,
            })
        }
        Decorator::AttachedToLeaves {
            probability,
            exclusion_radius_xz,
            exclusion_radius_y,
            required_empty_blocks,
            block_provider,
            directions,
        } => TreeDecorator::AttachedToLeaves(AttachedToLeavesTreeDecorator {
            probability: *probability,
            exclusion_radius_xz: i32::from(*exclusion_radius_xz),
            exclusion_radius_y: i32::from(*exclusion_radius_y),
            required_empty_blocks: i32::from(*required_empty_blocks),
            block_provider: state_provider(block_provider, sources)?,
            directions: directions.iter().copied().map(attach_direction).collect(),
        }),
    })
}

fn compile_roots(root: &RootDefinition, sources: &mut String) -> Result<RootPlacer> {
    let RootDefinition::Mangrove {
        trunk_offset_y,
        root_provider,
        above_root_placement,
        mangrove_root_placement: roots,
    } = root;
    let root_provider = state_provider(root_provider, sources)?;
    let above_root_placement = above_root_placement
        .as_ref()
        .map(|above| -> Result<_> {
            Ok(AboveRootPlacement {
                above_root_provider: state_provider(&above.above_root_provider, sources)?,
                above_root_placement_chance: above.above_root_placement_chance,
            })
        })
        .transpose()?;
    let muddy_roots_provider = state_provider(&roots.muddy_roots_provider, sources)?;
    let can_grow_through = block_ids(&roots.can_grow_through, sources)?
        .into_iter()
        .map(|id| id.as_u16())
        .collect::<Vec<_>>();
    let muddy_roots_in = block_ids(&roots.muddy_roots_in, sources)?
        .into_iter()
        .map(|id| id.as_u16())
        .collect::<Vec<_>>();
    Ok(RootPlacer::Mangrove(MangroveRootPlacer {
        trunk_offset_y: trunk_offset_y.clone(),
        root_provider,
        above_root_placement,
        mangrove_root_placement: MangroveRootPlacement {
            can_grow_through: can_grow_through.leak(),
            muddy_roots_in: muddy_roots_in.leak(),
            muddy_roots_provider,
            max_root_width: i32::from(roots.max_root_width),
            max_root_length: i32::from(roots.max_root_length),
            random_skew_chance: roots.random_skew_chance,
        },
    }))
}

pub(super) fn compile(definition: &TreeDefinition, sources: &mut String) -> Result<TreeFeature> {
    let heights = definition.trunk_placer.heights();
    let trunk = match &definition.trunk_placer {
        TrunkDefinition::Straight(_) => TrunkType::Straight(StraightTrunkPlacer),
        TrunkDefinition::Forking(_) => TrunkType::Forking(ForkingTrunkPlacer),
        TrunkDefinition::Giant(_) => TrunkType::Giant(GiantTrunkPlacer),
        TrunkDefinition::Fancy(_) => TrunkType::Fancy(FancyTrunkPlacer),
        TrunkDefinition::DarkOak(_) => TrunkType::DarkOak(DarkOakTrunkPlacer),
        TrunkDefinition::ThickPaleOak(_) => TrunkType::ThickPaleOak(
            pumpkin_world::generation::feature::features::tree::trunk::thick_pale_oak::ThickPaleOakTrunkPlacer,
        ),
        TrunkDefinition::Poplar {
            trunk_height_above_branches,
            branch_amount,
            ..
        } => TrunkType::Poplar(PoplarTrunkPlacer {
            trunk_height_above_branches: trunk_height_above_branches.clone(),
            branch_amount: branch_amount.clone(),
        }),
        TrunkDefinition::Bending {
            min_height_for_leaves,
            bend_length,
            ..
        } => TrunkType::Bending(BendingTrunkPlacer {
            min_height_for_leaves: *min_height_for_leaves,
            bend_length: bend_length.clone(),
        }),
        TrunkDefinition::Cherry {
            branch_count,
            branch_horizontal_length,
            branch_start_offset_from_top: start,
            branch_end_offset_from_top,
            ..
        } => TrunkType::Cherry(CherryTrunkPlacer {
            count: branch_count.clone(),
            horizontal_length: branch_horizontal_length.clone(),
            start_offset_from_top: UniformIntProvider::new(
                start.min_inclusive,
                start.max_inclusive,
            ),
            end_offset_from_top: branch_end_offset_from_top.clone(),
        }),
    };
    let (radius, offset) = definition.foliage_placer.size();
    let foliage = match &definition.foliage_placer {
        FoliageDefinition::Acacia { .. } => FoliageType::Acacia(AcaciaFoliagePlacer),
        FoliageDefinition::DarkOak { .. } => FoliageType::DarkOak(DarkOakFoliagePlacer),
        FoliageDefinition::MegaPine { crown_height, .. } => {
            FoliageType::MegaPine(MegaPineFoliagePlacer {
                crown_height: crown_height.clone(),
            })
        }
        FoliageDefinition::Cherry {
            height,
            wide_bottom_layer_hole_chance,
            corner_hole_chance,
            hanging_leaves_chance,
            hanging_leaves_extension_chance,
            ..
        } => FoliageType::Cherry(CherryFoliagePlacer {
            height: height.clone(),
            wide_bottom_layer_hole_chance: *wide_bottom_layer_hole_chance,
            corner_hole_chance: *corner_hole_chance,
            hanging_leaves_chance: *hanging_leaves_chance,
            hanging_leaves_extension_chance: *hanging_leaves_extension_chance,
        }),
        FoliageDefinition::Poplar {
            height,
            side_hole_chance,
            ..
        } => FoliageType::Poplar(PoplarFoliagePlacer {
            height: height.clone(),
            side_hole_chance: *side_hole_chance,
        }),
        FoliageDefinition::RandomSpread {
            foliage_height,
            leaf_placement_attempts,
            ..
        } => FoliageType::RandomSpread(
            pumpkin_world::generation::feature::features::tree::foliage::random_spread::RandomSpreadFoliagePlacer {
                foliage_height: foliage_height.clone(),
                leaf_placement_attempts: *leaf_placement_attempts,
            },
        ),
        FoliageDefinition::Blob { height, .. } => FoliageType::Blob(BlobFoliagePlacer {
            height: i32::from(*height),
        }),
        FoliageDefinition::Bush { height, .. } => FoliageType::Bush(BushFoliagePlacer {
            height: i32::from(*height),
        }),
        FoliageDefinition::Fancy { height, .. } => FoliageType::Fancy(LargeOakFoliagePlacer {
            height: i32::from(*height),
        }),
        FoliageDefinition::Pine { height, .. } => FoliageType::Pine(PineFoliagePlacer {
            height: height.clone(),
        }),
        FoliageDefinition::Spruce { trunk_height, .. } => FoliageType::Spruce(
            pumpkin_world::generation::feature::features::tree::foliage::spruce::SpruceFoliagePlacer {
                trunk_height: trunk_height.clone(),
            },
        ),
    };
    let (min_clipped_height, size) = match definition.minimum_size {
        MinimumSize::TwoLayers {
            limit,
            lower_size,
            upper_size,
            min_clipped_height,
        } => (
            min_clipped_height,
            FeatureSizeType::TwoLayersFeatureSize(TwoLayersFeatureSize {
                limit,
                lower_size,
                upper_size,
            }),
        ),
        MinimumSize::ThreeLayers {
            limit,
            upper_limit,
            lower_size,
            middle_size,
            upper_size,
            min_clipped_height,
        } => (
            min_clipped_height,
            FeatureSizeType::ThreeLayersFeatureSize(
                pumpkin_world::generation::feature::size::ThreeLayersFeatureSize {
                    limit,
                    upper_limit,
                    lower_size,
                    middle_size,
                    upper_size,
                },
            ),
        ),
    };
    Ok(TreeFeature {
        trunk_provider: state_provider(&definition.trunk_provider, sources)?,
        trunk_placer: TrunkPlacer {
            base_height: heights.base_height,
            height_rand_a: heights.height_rand_a,
            height_rand_b: heights.height_rand_b,
            r#type: trunk,
        },
        foliage_provider: state_provider(&definition.foliage_provider, sources)?,
        foliage_placer: FoliagePlacer {
            radius: radius.clone(),
            offset: offset.clone(),
            r#type: foliage,
        },
        minimum_size: FeatureSize {
            min_clipped_height,
            r#type: size,
        },
        ignore_vines: definition.ignore_vines,
        decorators: definition
            .decorators
            .iter()
            .map(|decorator| compile_decorator(decorator, sources))
            .collect::<Result<_>>()?,
        below_trunk_provider: state_provider(&definition.below_trunk_provider, sources)?,
        root_placer: definition
            .root_placer
            .as_deref()
            .map(|root| compile_roots(root, sources))
            .transpose()?,
    })
}

use pumpkin_hybrid_compat::{
    Result,
    worldgen::tree::{Decorator, FoliageDefinition, MinimumSize, TreeDefinition, TrunkDefinition},
};
use pumpkin_world::generation::feature::{
    features::tree::{
        TreeFeature,
        decorator::{TreeDecorator, pale_moss::PaleMossTreeDecorator},
        foliage::{
            FoliagePlacer, FoliageType, acacia::AcaciaFoliagePlacer, bush::BushFoliagePlacer,
            pine::PineFoliagePlacer,
        },
        trunk::{
            TrunkPlacer, TrunkType, bending::BendingTrunkPlacer, forking::ForkingTrunkPlacer,
            giant::GiantTrunkPlacer, straight::StraightTrunkPlacer,
        },
    },
    size::{FeatureSize, FeatureSizeType, TwoLayersFeatureSize},
};

use super::state_provider;

pub(super) fn compile(definition: &TreeDefinition, sources: &mut String) -> Result<TreeFeature> {
    let heights = definition.trunk_placer.heights();
    let trunk = match &definition.trunk_placer {
        TrunkDefinition::Straight(_) => TrunkType::Straight(StraightTrunkPlacer),
        TrunkDefinition::Forking(_) => TrunkType::Forking(ForkingTrunkPlacer),
        TrunkDefinition::Giant(_) => TrunkType::Giant(GiantTrunkPlacer),
        TrunkDefinition::Bending {
            min_height_for_leaves,
            bend_length,
            ..
        } => TrunkType::Bending(BendingTrunkPlacer {
            min_height_for_leaves: *min_height_for_leaves,
            bend_length: bend_length.clone(),
        }),
    };
    let (radius, offset) = definition.foliage_placer.size();
    let foliage = match &definition.foliage_placer {
        FoliageDefinition::Acacia { .. } => FoliageType::Acacia(AcaciaFoliagePlacer),
        FoliageDefinition::Bush { height, .. } => FoliageType::Bush(BushFoliagePlacer {
            height: i32::from(*height),
        }),
        FoliageDefinition::Pine { height, .. } => FoliageType::Pine(PineFoliagePlacer {
            height: height.clone(),
        }),
    };
    let MinimumSize::TwoLayers {
        limit,
        lower_size,
        upper_size,
        min_clipped_height,
    } = definition.minimum_size;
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
            r#type: FeatureSizeType::TwoLayersFeatureSize(TwoLayersFeatureSize {
                limit,
                lower_size,
                upper_size,
            }),
        },
        ignore_vines: definition.ignore_vines,
        decorators: definition
            .decorators
            .iter()
            .map(|decorator| {
                let &Decorator::PaleMoss {
                    ground_probability,
                    trunk_probability,
                    leaves_probability,
                } = decorator;
                TreeDecorator::PaleMoss(PaleMossTreeDecorator {
                    ground_probability,
                    trunk_probability,
                    leaves_probability,
                })
            })
            .collect(),
        below_trunk_provider: state_provider(&definition.below_trunk_provider, sources)?,
        root_placer: None,
    })
}

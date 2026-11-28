//! Repurposed Structures 7.8.4's feature types and placement modifiers, with their codecs'
//! fields, defaults and ranges. The host places them; a feature type it does not port yet is
//! refused by name.

use serde::Deserialize;

use super::density::resource_id;
use crate::Result;

/// `type` of the wrappers the feature reader puts each of the mod's features and placement
/// modifiers in.
pub const FEATURE: &str = "repurposed_structures:feature";
pub const PLACEMENT: &str = "repurposed_structures:placement";
const NAMESPACE: &str = "repurposed_structures:";
/// `RSFeatures`' 32 feature types.
const FEATURES: [&str; 32] = [
    "nbt_dungeon", "nbt_feature", "wither_skeleton_with_bow", "shulker_mob", "drowned_with_armor", "skeleton",
    "skeleton_horseman", "post_process_connecting_blocks", "structure_breakage", "structure_chains",
    "structure_end_rod_chains", "structure_chorus", "structure_crimson_plants", "structure_fire",
    "structure_netherwart", "structure_seagrass", "structure_vines", "structure_vines_and_leaves",
    "structure_hanging_moss", "structure_warped_plants", "structure_vine_breakage", "structure_grass",
    "structure_flowers", "structure_powder_snow", "structure_shelf_mushroom", "underwater_block_pile",
    "configurable_coral_tree", "configurable_coral_mushroom", "configurable_coral_claw",
    "ocean_temperature_random_selector", "mineshaft_minecarts", "mineshaft_supports",
];
const PLACEMENTS: [&str; 4] = [
    "repurposed_structures:unlimited_count",
    "repurposed_structures:min_distance_from_world_origin_placement",
    "repurposed_structures:snap_to_lower_non_air_placement",
    "repurposed_structures:minus_eight_placement",
];

/// Wraps each of the mod's features and placement modifiers in a feature or placed feature as
/// `{"type": FEATURE | PLACEMENT, "rs": …}`, at any depth. Its trunk placer stays as it is.
pub fn wrap(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Array(items) => items.iter_mut().for_each(wrap),
        serde_json::Value::Object(object) => {
            for inner in object.values_mut() {
                wrap(inner);
            }
            let kind = object
                .get("type")
                .and_then(serde_json::Value::as_str)
                .filter(|kind| {
                    PLACEMENTS.contains(kind)
                        || kind.strip_prefix(NAMESPACE).is_some_and(|name| FEATURES.contains(&name))
                })
                .map(str::to_owned);
            if let Some(kind) = kind {
                let inner = std::mem::take(object);
                let wrapper = if PLACEMENTS.contains(&kind.as_str()) { PLACEMENT } else { FEATURE };
                object.insert("type".to_owned(), wrapper.into());
                object.insert("rs".to_owned(), serde_json::Value::Object(inner));
            }
        }
        _ => {}
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct WeightedId {
    pub identifier: String,
    pub weight: i32,
}

/// `Skeletons` and `SkeletonHorseman`'s fields.
#[derive(Clone, Debug, Deserialize)]
pub struct Skeleton {
    pub held_item: Option<String>,
    pub helmet: Option<String>,
    pub chestplate: Option<String>,
    pub leggings: Option<String>,
    pub boots: Option<String>,
    pub speed_modifier: f32,
    pub health: i32,
}

/// The block sets of the configurable corals.
#[derive(Clone, Debug, Deserialize)]
pub struct Corals {
    pub main_blocks: BlockList,
    pub wall_blocks: BlockList,
    pub floor_blocks: BlockList,
}

fn empty_list() -> String {
    "minecraft:empty".to_owned()
}
fn chest() -> String {
    "minecraft:chest".to_owned()
}

const fn five() -> i32 {
    5
}

#[derive(Clone, Deserialize)]
#[serde(tag = "type")]
pub enum RepurposedFeature {
    #[serde(rename = "repurposed_structures:structure_vines")]
    Vines {
        attempts: i32,
        length: i32,
        xz_range: i32,
        #[serde(default = "five")]
        height_range: i32,
    },
    #[serde(rename = "repurposed_structures:structure_hanging_moss")]
    HangingMoss {
        attempts: i32,
        length: i32,
        xz_range: i32,
        #[serde(default = "five")]
        height_range: i32,
    },
    #[serde(rename = "repurposed_structures:structure_shelf_mushroom")]
    ShelfMushroom {
        attempts: i32,
        xz_range: i32,
        #[serde(default = "five")]
        height_range: i32,
    },
    #[serde(rename = "repurposed_structures:mineshaft_supports")]
    MineshaftSupports {
        arch_blocks: Vec<String>,
        pillar_state: super::MaterialBlock,
        fence_state: super::MaterialBlock,
        target_floor_block: String,
        #[serde(default)]
        is_water_based: bool,
        #[serde(default)]
        arch_only: bool,
    },
    #[serde(rename = "repurposed_structures:mineshaft_minecarts")]
    MineshaftMinecarts {
        minecart_nbt_file: String,
        #[serde(default)]
        is_water_based: bool,
    },
    #[serde(rename = "repurposed_structures:structure_powder_snow")]
    PowderSnow { range: i32 },
    #[serde(rename = "repurposed_structures:structure_fire")]
    Fire { attempts: i32 },
    #[serde(rename = "repurposed_structures:structure_seagrass")]
    Seagrass { attempts: i32 },
    #[serde(rename = "repurposed_structures:structure_netherwart")]
    Netherwart { attempts: i32 },
    #[serde(rename = "repurposed_structures:structure_chains")]
    Chains { attempts: i32 },
    #[serde(rename = "repurposed_structures:structure_end_rod_chains")]
    EndRodChains { attempts: i32 },
    #[serde(rename = "repurposed_structures:structure_chorus")]
    Chorus { attempts: i32 },
    #[serde(rename = "repurposed_structures:structure_grass")]
    Grass { attempts: i32, range: i32 },
    #[serde(rename = "repurposed_structures:structure_flowers")]
    Flowers { attempts: i32, range: i32 },
    #[serde(rename = "repurposed_structures:structure_vine_breakage")]
    VineBreakage { attempts: i32, length: i32 },
    #[serde(rename = "repurposed_structures:structure_vines_and_leaves")]
    VinesAndLeaves { attempts: i32, length: i32 },
    #[serde(rename = "repurposed_structures:structure_crimson_plants")]
    CrimsonPlants { attempts: i32, length: i32 },
    #[serde(rename = "repurposed_structures:structure_warped_plants")]
    WarpedPlants { attempts: i32, length: i32 },
    #[serde(rename = "repurposed_structures:nbt_feature")]
    NbtFeature {
        #[serde(default)]
        allow_liquid: bool,
        #[serde(default)]
        height_offset: i32,
        nbt_entries: Vec<WeightedId>,
        processors: Option<String>,
    },
    #[serde(rename = "repurposed_structures:skeleton")]
    Skeleton(Skeleton),
    #[serde(rename = "repurposed_structures:skeleton_horseman")]
    SkeletonHorseman(Skeleton),
    #[serde(rename = "repurposed_structures:wither_skeleton_with_bow")]
    WitherSkeletonWithBow {},
    #[serde(rename = "repurposed_structures:shulker_mob")]
    ShulkerMob {},
    #[serde(rename = "repurposed_structures:drowned_with_armor")]
    DrownedWithArmor {},
    #[serde(rename = "repurposed_structures:post_process_connecting_blocks")]
    PostProcessConnectingBlocks {},
    #[serde(rename = "repurposed_structures:structure_breakage")]
    Breakage { chance: f32 },
    #[serde(rename = "repurposed_structures:configurable_coral_tree")]
    CoralTree(Corals),
    #[serde(rename = "repurposed_structures:configurable_coral_mushroom")]
    CoralMushroom(Corals),
    #[serde(rename = "repurposed_structures:configurable_coral_claw")]
    CoralClaw(Corals),
    /// Its `state_provider`, which the feature builder reads as a vanilla provider.
    #[serde(rename = "repurposed_structures:underwater_block_pile")]
    UnderwaterBlockPile { state_provider: serde_json::Value },
    /// Its two `HolderSet<PlacedFeature>`, which the feature builder reads.
    #[serde(rename = "repurposed_structures:ocean_temperature_random_selector")]
    OceanTemperatureRandomSelector {
        warm_features: serde_json::Value,
        cold_features: serde_json::Value,
    },
    #[serde(rename = "repurposed_structures:nbt_dungeon")]
    NbtDungeon {
        #[serde(default)]
        replace_air: bool,
        min_air_space: i32,
        max_air_space: i32,
        max_num_of_loot_blocks: i32,
        #[serde(default)]
        air_requirement_is_now_water: bool,
        #[serde(default)]
        structure_y_offset: i32,
        #[serde(default = "chest")]
        loot_block: String,
        loot_block_loottable_identifier: String,
        rs_spawner_identifier: String,
        processors: String,
        #[serde(default = "empty_list")]
        post_processors: String,
        dungeon_nbt_entries: Vec<WeightedId>,
        chance_of_spawning_loot_block_at_spot: Option<f32>,
    },
}

/// `HolderSet<Block>`: a tag or a list of blocks.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum BlockList {
    One(String),
    Many(Vec<String>),
}

#[derive(Clone, Deserialize)]
#[serde(tag = "type")]
pub enum RepurposedPlacement {
    #[serde(rename = "repurposed_structures:unlimited_count")]
    UnlimitedCount { count: pumpkin_util::math::int_provider::IntProvider },
    #[serde(rename = "repurposed_structures:min_distance_from_world_origin_placement")]
    MinDistanceFromWorldOrigin { min_distance_from_world_origin: i32 },
    #[serde(rename = "repurposed_structures:snap_to_lower_non_air_placement")]
    SnapToLowerNonAir {},
    #[serde(rename = "repurposed_structures:minus_eight_placement")]
    MinusEight {},
}

fn weights(entries: &mut [WeightedId]) -> Result<()> {
    for entry in entries {
        if entry.weight < 1 {
            return Err("repurposed_structures: weight fuera de 1..".into());
        }
        entry.identifier = resource_id(&entry.identifier)?;
    }
    Ok(())
}

impl RepurposedFeature {
    /// The codecs' ranges, and the identifiers in full.
    pub fn validate(&mut self) -> Result<()> {
        let attempts = |value: i32| (1..=1_000_000).contains(&value);
        let range = |value: i32| (1..=200).contains(&value);
        let valid = match self {
            Self::Vines { attempts: a, length, xz_range, height_range }
            | Self::HangingMoss { attempts: a, length, xz_range, height_range } => {
                attempts(*a) && range(*length) && range(*xz_range) && range(*height_range)
            }
            Self::ShelfMushroom { attempts: a, xz_range, height_range } => attempts(*a) && range(*xz_range) && range(*height_range),
            Self::Fire { attempts: a }
            | Self::Seagrass { attempts: a }
            | Self::Netherwart { attempts: a }
            | Self::Chains { attempts: a }
            | Self::EndRodChains { attempts: a }
            | Self::Chorus { attempts: a } => attempts(*a),
            Self::Grass { attempts: a, range: r } | Self::Flowers { attempts: a, range: r } => attempts(*a) && range(*r),
            Self::CrimsonPlants { attempts: a, length }
            | Self::WarpedPlants { attempts: a, length }
            | Self::VineBreakage { attempts: a, length }
            | Self::VinesAndLeaves { attempts: a, length } => attempts(*a) && range(*length),
            Self::PowderSnow { range: r } => range(*r),
            Self::MineshaftSupports { .. } | Self::MineshaftMinecarts { .. } => true,
            Self::NbtFeature { .. } | Self::NbtDungeon { .. } => true,
            Self::Skeleton(skeleton) | Self::SkeletonHorseman(skeleton) => skeleton.speed_modifier >= 0.0 && skeleton.health >= 0,
            Self::Breakage { chance } => (0.0..=1.0).contains(chance),
            Self::WitherSkeletonWithBow {}
            | Self::ShulkerMob {}
            | Self::DrownedWithArmor {}
            | Self::PostProcessConnectingBlocks {}
            | Self::CoralTree(_)
            | Self::CoralMushroom(_)
            | Self::CoralClaw(_)
            | Self::UnderwaterBlockPile { .. } => true,
            Self::OceanTemperatureRandomSelector { warm_features, cold_features } => {
                let set = |value: &serde_json::Value| !value.is_null() && value.as_array().is_none_or(|list| !list.is_empty());
                set(warm_features) && set(cold_features)
            }
        };
        if !valid {
            return Err("repurposed_structures: un campo de la feature fuera del rango de su códec".into());
        }
        match self {
            Self::NbtFeature {
                nbt_entries,
                processors,
                ..
            } => {
                weights(nbt_entries)?;
                if let Some(list) = processors {
                    *list = resource_id(list)?;
                }
            }
            Self::NbtDungeon {
                min_air_space,
                max_air_space,
                max_num_of_loot_blocks,
                loot_block,
                loot_block_loottable_identifier,
                rs_spawner_identifier,
                processors,
                post_processors,
                dungeon_nbt_entries,
                chance_of_spawning_loot_block_at_spot,
                ..
            } => {
                if *min_air_space < 0
                    || *max_air_space < 0
                    || !(0..=100).contains(max_num_of_loot_blocks)
                    || chance_of_spawning_loot_block_at_spot.is_some_and(|chance| !(0.0..=1.0).contains(&chance))
                {
                    return Err("nbt_dungeon: un campo fuera del rango de su códec".into());
                }
                if max_air_space <= min_air_space {
                    return Err("nbt_dungeon: min_air_space has to be smaller than max_air_space".into());
                }
                weights(dungeon_nbt_entries)?;
                for id in [
                    loot_block,
                    loot_block_loottable_identifier,
                    rs_spawner_identifier,
                    processors,
                    post_processors,
                ] {
                    *id = resource_id(id)?;
                }
            }
            Self::MineshaftSupports {
                arch_blocks,
                target_floor_block,
                ..
            } => {
                for block in arch_blocks.iter_mut() {
                    *block = resource_id(block)?;
                }
                *target_floor_block = resource_id(target_floor_block)?;
            }
            Self::MineshaftMinecarts { minecart_nbt_file, .. } => *minecart_nbt_file = resource_id(minecart_nbt_file)?,
            _ => {}
        }
        Ok(())
    }
}

impl RepurposedFeature {
    /// The templates and processor lists the feature names.
    pub fn visit_references(&self, visit: &mut impl FnMut(&'static str, &str)) {
        match self {
            Self::NbtFeature {
                nbt_entries,
                processors,
                ..
            } => {
                for entry in nbt_entries {
                    visit("structure_template", &entry.identifier);
                }
                if let Some(list) = processors {
                    visit("processor_list", list);
                }
            }
            Self::NbtDungeon {
                dungeon_nbt_entries,
                processors,
                post_processors,
                ..
            } => {
                for entry in dungeon_nbt_entries {
                    visit("structure_template", &entry.identifier);
                }
                for list in [processors, post_processors] {
                    if list != "minecraft:empty" {
                        visit("processor_list", list);
                    }
                }
            }
            Self::MineshaftMinecarts { minecart_nbt_file, .. } => visit("structure_template", minecart_nbt_file),
            Self::OceanTemperatureRandomSelector { warm_features, cold_features } => {
                for set in [warm_features, cold_features] {
                    let names = set.as_array().map_or_else(|| vec![set], |list| list.iter().collect());
                    for name in names.into_iter().filter_map(serde_json::Value::as_str) {
                        if !name.starts_with('#') {
                            visit("placed_feature", name);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

impl RepurposedPlacement {
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::UnlimitedCount { count } if count.get_min() < 0 => {
                Err("unlimited_count: count negativo".into())
            }
            Self::MinDistanceFromWorldOrigin {
                min_distance_from_world_origin,
            } if *min_distance_from_world_origin < 0 => {
                Err("min_distance_from_world_origin_placement: distancia negativa".into())
            }
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_features_and_placements_but_not_trunk_placers() {
        let mut placed = serde_json::json!({
            "feature": {"type": "repurposed_structures:nbt_feature", "config": 1},
            "placement": [
                {"type": "repurposed_structures:unlimited_count", "count": 2},
                {"type": "minecraft:in_square"}
            ],
            "trunk": {"type": "repurposed_structures:thick_pale_oak_trunk_placer"}
        });
        wrap(&mut placed);
        assert_eq!(placed["feature"]["type"], FEATURE);
        assert_eq!(placed["placement"][0]["type"], PLACEMENT);
        assert_eq!(placed["placement"][1]["type"], "minecraft:in_square");
        assert_eq!(placed["trunk"]["type"], "repurposed_structures:thick_pale_oak_trunk_placer");
    }
}

use serde::{Deserialize, Serialize};

use super::{density::resource_id, fabric::VerticalAnchor, material::MaterialBlock};
use crate::Result;

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum FabricStructure {
    #[serde(rename = "minecraft:jigsaw", alias = "jigsaw")]
    Jigsaw(JigsawStructure),
    /// Formations' `SimpleStructure`: one element of `template` at a random column of the
    /// start chunk, at the height its `placement` finds.
    #[serde(rename = "formations:simple")]
    FormationsSimple(FormationsSimple),
    /// Formations' `PiecedStructure`: as `formations:simple`, with jigsaw children.
    #[serde(rename = "formations:pieced")]
    FormationsPieced(FormationsPieced),
    /// Repurposed Structures' `GenericJigsawStructure`, assembled by its
    /// `PieceLimitedJigsawManager`.
    #[serde(rename = "repurposed_structures:generic_jigsaw_structure")]
    RepurposedJigsaw(RepurposedJigsaw),
    /// Repurposed Structures' `GenericNetherJigsawStructure`: the same assembly, placed on the
    /// Nether's highest or lowest land.
    #[serde(rename = "repurposed_structures:generic_nether_jigsaw_structure")]
    RepurposedNetherJigsaw(RepurposedJigsaw),
    /// Repurposed Structures' `MineshaftStructure`: the generic structure, moved below the
    /// terrain instead of centered and buried.
    #[serde(rename = "repurposed_structures:generic_mineshaft")]
    RepurposedMineshaft(RepurposedJigsaw),
    /// `CityNetherStructure`, `ShipwreckNetherStructure` and `StrongholdEndStructure`: the
    /// generic structure's codec, with a check of their own for open air or thick land.
    #[serde(rename = "repurposed_structures:city_nether_structure")]
    RepurposedCityNether(RepurposedJigsaw),
    #[serde(rename = "repurposed_structures:shipwreck_nether_structure")]
    RepurposedShipwreckNether(RepurposedJigsaw),
    #[serde(rename = "repurposed_structures:stronghold_end")]
    RepurposedStrongholdEnd(RepurposedJigsaw),
    /// `MineshaftEndStructure`: the generic assembly started inside an End island, under its
    /// top.
    #[serde(rename = "repurposed_structures:mineshaft_end")]
    RepurposedMineshaftEnd(RepurposedJigsaw),
    /// Repurposed Structures' `MansionStructure`: the woodland mansion layout over its
    /// `mansions/<mansion_type>/` pools, standing on pillars of `foundation_block`.
    #[serde(rename = "repurposed_structures:mansion_structure")]
    RepurposedMansion(RepurposedMansion),
    /// Repurposed Structures' `MonumentStructure`: the ocean monument room graph over its
    /// `monuments/<monument_type>/` pools.
    #[serde(rename = "repurposed_structures:monument_structure")]
    RepurposedMonument(RepurposedMonument),
}

/// The fields of `MonumentStructure.CODEC`.
#[derive(Deserialize)]
pub struct RepurposedMonument {
    pub biomes: BiomeSelection,
    pub step: DecorationStep,
    #[serde(default)]
    pub terrain_adaptation: TerrainAdaptation,
    #[serde(default)]
    pub spawn_overrides: std::collections::BTreeMap<String, SpawnOverride>,
    pub monument_type: String,
    pub valid_biome_radius_check: Option<i32>,
    pub fixed_y_spawn: Option<i32>,
    pub center_terrain_height_weight: Option<f32>,
    pub liquid_settings: Option<LiquidSettings>,
}

/// The fields of `MansionStructure.CODEC`; its record codec ignores the rest, as the
/// `start_height` its own files carry.
#[derive(Deserialize)]
pub struct RepurposedMansion {
    pub biomes: BiomeSelection,
    pub step: DecorationStep,
    #[serde(default)]
    pub terrain_adaptation: TerrainAdaptation,
    #[serde(default)]
    pub spawn_overrides: std::collections::BTreeMap<String, SpawnOverride>,
    pub mansion_type: String,
    pub foundation_block: MaterialBlock,
    #[serde(default = "pillar_only_to_land")]
    pub pillar_only_to_land: bool,
    pub valid_biome_radius_check: Option<i32>,
    pub liquid_settings: Option<LiquidSettings>,
}

const fn pillar_only_to_land() -> bool {
    true
}

/// The fields of Repurposed Structures' two jigsaw structure codecs. Their record codecs ignore
/// fields they do not know, as `ledge_spot_offset` in some of its own files.
#[derive(Deserialize)]
pub struct RepurposedJigsaw {
    pub biomes: BiomeSelection,
    pub step: DecorationStep,
    #[serde(default)]
    pub terrain_adaptation: TerrainAdaptation,
    #[serde(default)]
    pub spawn_overrides: std::collections::BTreeMap<String, SpawnOverride>,
    pub start_pool: String,
    pub size: i32,
    pub y_allowance: Option<YAllowance>,
    pub start_height: StartHeight,
    pub project_start_to_heightmap: Option<SurfaceHeightmap>,
    #[serde(default)]
    pub cannot_spawn_in_liquid: bool,
    pub terrain_height_radius_check: Option<i32>,
    pub allowed_terrain_height_range: Option<i32>,
    pub valid_biome_radius_check: Option<i32>,
    #[serde(default)]
    pub pools_that_ignore_boundaries: Vec<String>,
    pub max_distance_from_center: Option<i32>,
    pub burying_type: Option<BuryingType>,
    #[serde(default)]
    pub use_bounding_box_hack: bool,
    pub liquid_settings: Option<LiquidSettings>,
    /// Only the Nether structure's codec has these.
    pub ledge_offset_y: Option<i32>,
    /// Only `MineshaftEndStructure`'s codec has this.
    pub min_island_thickness_allowed: Option<i32>,
    pub land_search_direction: Option<LandSearch>,
}

/// `YRangeAllowance`.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct YAllowance {
    pub min_y_allowed: Option<i32>,
    pub max_y_allowed: Option<i32>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum BuryingType {
    #[serde(rename = "LOWEST_CORNER")]
    LowestCorner,
    #[serde(rename = "AVERAGE_LAND")]
    AverageLand,
    #[serde(rename = "LOWEST_SIDE")]
    LowestSide,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum LandSearch {
    #[serde(rename = "HIGHEST_LAND")]
    HighestLand,
    #[serde(rename = "LOWEST_LAND")]
    LowestLand,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FormationsSimple {
    pub biomes: BiomeSelection,
    pub step: DecorationStep,
    #[serde(default)]
    pub terrain_adaptation: TerrainAdaptation,
    #[serde(default)]
    pub spawn_overrides: std::collections::BTreeMap<String, SpawnOverride>,
    /// A template pool; Formations also takes an inline element, which no pack uses.
    pub template: String,
    pub placement: FormationsPlacement,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FormationsPieced {
    pub biomes: BiomeSelection,
    pub step: DecorationStep,
    #[serde(default)]
    pub terrain_adaptation: TerrainAdaptation,
    #[serde(default)]
    pub spawn_overrides: std::collections::BTreeMap<String, SpawnOverride>,
    pub start_pool: String,
    pub max_depth: i32,
    pub max_distance_from_center: i32,
    pub placement: FormationsPlacement,
}

/// Formations' `StructurePlacement`: how a structure finds its height.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FormationsPlacement {
    Surface,
    Ceiling,
    OnWater,
    OnLava,
    Underground,
    UndergroundSurface,
    UndergroundBuried,
    UndergroundCeiling,
    UndergroundOnLava,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JigsawStructure {
    pub biomes: BiomeSelection,
    pub step: DecorationStep,
    #[serde(default)]
    pub terrain_adaptation: TerrainAdaptation,
    #[serde(default)]
    pub spawn_overrides: std::collections::BTreeMap<String, SpawnOverride>,
    pub start_pool: String,
    pub start_jigsaw_name: Option<String>,
    pub size: i32,
    pub start_height: StartHeight,
    pub project_start_to_heightmap: Option<SurfaceHeightmap>,
    pub dimension_padding: Option<DimensionPadding>,
    pub max_distance_from_center: JigsawDistance,
    pub use_expansion_hack: bool,
    pub liquid_settings: Option<LiquidSettings>,
    /// Vanilla `PoolAliasBinding`s, resolved once per structure start.
    #[serde(default)]
    pub pool_aliases: Vec<PoolAlias>,
}

/// Vanilla `PoolAliasBinding.CODEC`.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum PoolAlias {
    #[serde(rename = "minecraft:direct", alias = "direct")]
    Direct { alias: String, target: String },
    #[serde(rename = "minecraft:random", alias = "random")]
    Random {
        alias: String,
        targets: Vec<WeightedPoolTarget>,
    },
    #[serde(rename = "minecraft:random_group", alias = "random_group")]
    RandomGroup { groups: Vec<WeightedPoolGroup> },
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WeightedPoolTarget {
    pub data: String,
    pub weight: u32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WeightedPoolGroup {
    pub data: Vec<PoolAlias>,
    pub weight: u32,
}

impl PoolAlias {
    /// Normalizes the pool ids, refusing malformed ones.
    pub fn validate(&mut self) -> Result<()> {
        match self {
            Self::Direct { alias, target } => {
                *alias = resource_id(alias)?;
                *target = resource_id(target)?;
            }
            Self::Random { alias, targets } => {
                *alias = resource_id(alias)?;
                for target in targets {
                    target.data = resource_id(&target.data)?;
                }
            }
            Self::RandomGroup { groups } => {
                for group in groups {
                    for binding in &mut group.data {
                        binding.validate()?;
                    }
                }
            }
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiquidSettings {
    ApplyWaterlogging,
    IgnoreWaterlogging,
}

const MAX_VERTICAL_DISTANCE: i32 = 4064;

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum JigsawDistance {
    Uniform(i32),
    Axes {
        horizontal: i32,
        #[serde(default = "default_vertical_distance")]
        vertical: i32,
    },
}

fn default_vertical_distance() -> i32 {
    MAX_VERTICAL_DISTANCE
}

impl JigsawDistance {
    pub const fn axes(&self) -> (i32, i32) {
        match *self {
            Self::Uniform(distance) => (distance, distance),
            Self::Axes {
                horizontal,
                vertical,
            } => (horizontal, vertical),
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecorationStep {
    RawGeneration,
    Lakes,
    LocalModifications,
    UndergroundStructures,
    SurfaceStructures,
    Strongholds,
    UndergroundOres,
    UndergroundDecoration,
    FluidSprings,
    VegetalDecoration,
    TopLayerModification,
}

/// `StructureSpawnOverride`: the mobs that replace the biome's for one category.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpawnOverride {
    pub bounding_box: OverrideBox,
    pub spawns: Vec<OverrideSpawn>,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum OverrideBox {
    Piece,
    Full,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OverrideSpawn {
    #[serde(rename = "type")]
    pub entity: String,
    pub count: pumpkin_util::math::int_provider::IntProvider,
    pub weight: u32,
}

/// `MobCategory` names a structure's `spawn_overrides` may use.
const MOB_CATEGORIES: [&str; 8] = [
    "monster",
    "creature",
    "ambient",
    "axolotls",
    "underground_water_creature",
    "water_creature",
    "water_ambient",
    "misc",
];

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
pub enum BiomeSelection {
    Id(String),
    List(Vec<String>),
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerrainAdaptation {
    #[default]
    None,
    BeardThin,
    BeardBox,
    Bury,
    Encapsulate,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SurfaceHeightmap {
    WorldSurface,
    WorldSurfaceWg,
    OceanFloor,
    OceanFloorWg,
}

#[derive(Clone, Deserialize)]
#[serde(untagged)]
pub enum StartHeight {
    Provider(HeightProvider),
    Anchor(VerticalAnchor),
}

#[derive(Clone, Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum HeightProvider {
    #[serde(rename = "minecraft:constant", alias = "constant")]
    Constant { value: VerticalAnchor },
    #[serde(rename = "minecraft:uniform", alias = "uniform")]
    Uniform {
        min_inclusive: VerticalAnchor,
        max_inclusive: VerticalAnchor,
    },
    #[serde(rename = "minecraft:trapezoid", alias = "trapezoid")]
    Trapezoid {
        min_inclusive: VerticalAnchor,
        max_inclusive: VerticalAnchor,
        plateau: Option<u16>,
    },
}

/// Normalizes the mob ids of `spawn_overrides`, refusing unknown categories and counts.
fn validate_spawn_overrides(
    spawn_overrides: &mut std::collections::BTreeMap<String, SpawnOverride>,
) -> Result<()> {
    for (category, spawn_override) in spawn_overrides {
        if !MOB_CATEGORIES.contains(&category.as_str()) {
            return Err(format!("jigsaw: categoría {category} fuera de spawn_overrides").into());
        }
        for spawn in &mut spawn_override.spawns {
            spawn.entity = resource_id(&spawn.entity)?;
            if !(1..=i32::from(u8::MAX)).contains(&spawn.count.get_min())
                || spawn.count.get_max() < spawn.count.get_min()
                || spawn.count.get_max() > i32::from(u8::MAX)
            {
                return Err("jigsaw: count de spawn_overrides fuera de 1..=255".into());
            }
        }
    }
    Ok(())
}

fn validate_biomes(biomes: &mut BiomeSelection) -> Result<()> {
    match biomes {
        BiomeSelection::Id(id) => {
            *id = match id.strip_prefix('#') {
                Some(tag) => format!("#{}", resource_id(tag)?),
                None => resource_id(id)?,
            };
        }
        BiomeSelection::List(ids) => {
            for id in ids {
                *id = resource_id(id)?;
            }
        }
    }
    Ok(())
}

impl RepurposedJigsaw {
    /// The ranges of the codecs; `nether` for the Nether structure, which needs its search.
    fn validate(&mut self, nether: bool) -> Result<()> {
        validate_spawn_overrides(&mut self.spawn_overrides)?;
        let range = |value: Option<i32>, min: i32, max: i32| value.is_none_or(|value| (min..=max).contains(&value));
        if !(0..=30).contains(&self.size)
            || !range(self.terrain_height_radius_check, 1, 100)
            || !range(self.allowed_terrain_height_range, 1, 1000)
            || !range(self.valid_biome_radius_check, 1, 100)
            || !range(self.max_distance_from_center, 1, 128)
            || !range(self.ledge_offset_y, 0, 100)
        {
            return Err("repurposed_structures: un campo fuera del rango de su códec".into());
        }
        if nether != self.land_search_direction.is_some() {
            return Err("repurposed_structures: land_search_direction solo en la estructura del Nether".into());
        }
        if nether
            && (self.project_start_to_heightmap.is_some()
                || self.burying_type.is_some()
                || self.terrain_height_radius_check.is_some()
                || self.allowed_terrain_height_range.is_some())
        {
            // The Nether codec has none of these: Repurposed Structures ignores them.
            self.project_start_to_heightmap = None;
            self.burying_type = None;
            self.terrain_height_radius_check = None;
            self.allowed_terrain_height_range = None;
        }
        if !nether {
            self.ledge_offset_y = None;
        }
        if let Some(allowance) = self.y_allowance
            && let (Some(min), Some(max)) = (allowance.min_y_allowed, allowance.max_y_allowed)
            && max < min
        {
            return Err("repurposed_structures: maxYAllowed menor que minYAllowed".into());
        }
        self.start_pool = resource_id(&self.start_pool)?;
        for pool in &mut self.pools_that_ignore_boundaries {
            *pool = resource_id(pool)?;
        }
        validate_biomes(&mut self.biomes)?;
        match &self.start_height {
            StartHeight::Anchor(value)
            | StartHeight::Provider(HeightProvider::Constant { value }) => value.validate(),
            StartHeight::Provider(
                HeightProvider::Uniform {
                    min_inclusive,
                    max_inclusive,
                }
                | HeightProvider::Trapezoid {
                    min_inclusive,
                    max_inclusive,
                    ..
                },
            ) => {
                min_inclusive.validate()?;
                max_inclusive.validate()
            }
        }
    }
}

impl FabricStructure {
    pub(super) fn validate(&mut self) -> Result<()> {
        let structure = match self {
            Self::Jigsaw(structure) => structure,
            Self::RepurposedJigsaw(structure)
            | Self::RepurposedMineshaft(structure)
            | Self::RepurposedCityNether(structure)
            | Self::RepurposedShipwreckNether(structure)
            | Self::RepurposedStrongholdEnd(structure) => {
                return structure.validate(false);
            }
            Self::RepurposedMineshaftEnd(structure) => {
                if structure.min_island_thickness_allowed.is_some_and(|thickness| !(1..=1000).contains(&thickness)) {
                    return Err("repurposed_structures: un campo fuera del rango de su códec".into());
                }
                return structure.validate(false);
            }
            Self::RepurposedNetherJigsaw(structure) => return structure.validate(true),
            Self::RepurposedMansion(structure) => {
                validate_spawn_overrides(&mut structure.spawn_overrides)?;
                if structure.valid_biome_radius_check.is_some_and(|radius| !(1..=100).contains(&radius)) {
                    return Err("repurposed_structures: un campo fuera del rango de su códec".into());
                }
                structure.mansion_type = structure.mansion_type.to_lowercase();
                return validate_biomes(&mut structure.biomes);
            }
            Self::RepurposedMonument(structure) => {
                validate_spawn_overrides(&mut structure.spawn_overrides)?;
                if structure.valid_biome_radius_check.is_some_and(|radius| !(1..=100).contains(&radius)) {
                    return Err("repurposed_structures: un campo fuera del rango de su códec".into());
                }
                structure.monument_type = structure.monument_type.to_lowercase();
                return validate_biomes(&mut structure.biomes);
            }
            Self::FormationsSimple(structure) => {
                validate_spawn_overrides(&mut structure.spawn_overrides)?;
                structure.template = resource_id(&structure.template)?;
                return validate_biomes(&mut structure.biomes);
            }
            Self::FormationsPieced(structure) => {
                validate_spawn_overrides(&mut structure.spawn_overrides)?;
                // `Codec.intRange` of `PiecedStructure.CODEC`.
                if !(0..=7).contains(&structure.max_depth)
                    || !(1..=128).contains(&structure.max_distance_from_center)
                {
                    return Err(
                        "formations:pieced: max_depth o max_distance_from_center fuera de rango"
                            .into(),
                    );
                }
                structure.start_pool = resource_id(&structure.start_pool)?;
                return validate_biomes(&mut structure.biomes);
            }
        };
        validate_spawn_overrides(&mut structure.spawn_overrides)?;
        if !(0..=20).contains(&structure.size) {
            return Err("jigsaw: size fuera de 0..=20".into());
        }
        let max_distance = if matches!(structure.terrain_adaptation, TerrainAdaptation::None) {
            128
        } else {
            116
        };
        let (horizontal, vertical) = structure.max_distance_from_center.axes();
        if !(1..=max_distance).contains(&horizontal)
            || !(1..=MAX_VERTICAL_DISTANCE).contains(&vertical)
            || structure.dimension_padding.is_some_and(|padding| {
                let (bottom, top) = padding.sides();
                !(0..=2032).contains(&bottom) || !(0..=2032).contains(&top)
            })
        {
            return Err(
                "jigsaw: max_distance_from_center o dimension_padding fuera de rango".into(),
            );
        }
        structure.start_pool = resource_id(&structure.start_pool)?;
        for alias in &mut structure.pool_aliases {
            alias.validate()?;
        }
        if let Some(name) = &mut structure.start_jigsaw_name {
            *name = resource_id(name)?;
        }
        validate_biomes(&mut structure.biomes)?;
        match &structure.start_height {
            StartHeight::Anchor(value)
            | StartHeight::Provider(HeightProvider::Constant { value }) => value.validate(),
            StartHeight::Provider(
                HeightProvider::Uniform {
                    min_inclusive,
                    max_inclusive,
                }
                | HeightProvider::Trapezoid {
                    min_inclusive,
                    max_inclusive,
                    ..
                },
            ) => {
                min_inclusive.validate()?;
                max_inclusive.validate()
            }
        }
    }

    /// The start pool; a mansion has none.
    pub fn start_pool(&self) -> Option<&str> {
        Some(match self {
            Self::Jigsaw(structure) => &structure.start_pool,
            Self::FormationsSimple(structure) => &structure.template,
            Self::FormationsPieced(structure) => &structure.start_pool,
            Self::RepurposedJigsaw(structure)
            | Self::RepurposedNetherJigsaw(structure)
            | Self::RepurposedMineshaft(structure)
            | Self::RepurposedCityNether(structure)
            | Self::RepurposedShipwreckNether(structure)
            | Self::RepurposedStrongholdEnd(structure)
            | Self::RepurposedMineshaftEnd(structure) => &structure.start_pool,
            Self::RepurposedMansion(_) | Self::RepurposedMonument(_) => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_formations_structures_and_checks_their_codec_ranges() {
        let mut simple: FabricStructure = serde_json::from_str(
            r##"{"type":"formations:simple","template":"example:huts","placement":"on_water",
                "biomes":"#example:has_hut","step":"surface_structures",
                "terrain_adaptation":"beard_thin","spawn_overrides":{}}"##,
        )
        .unwrap();
        simple.validate().unwrap();
        assert_eq!(simple.start_pool(), Some("example:huts"));
        let pieced = |depth: i32| {
            serde_json::from_value::<FabricStructure>(serde_json::json!({
                "type": "formations:pieced", "start_pool": "example:fountains", "max_depth": depth,
                "max_distance_from_center": 116, "placement": "surface",
                "biomes": "minecraft:plains", "step": "surface_structures"
            }))
            .unwrap()
        };
        pieced(2).validate().unwrap();
        assert!(
            pieced(8).validate().is_err(),
            "PiecedStructure takes max_depth 0..=7"
        );
    }

    #[test]
    fn reads_independent_jigsaw_distances_and_checks_their_limits() {
        let mut json = serde_json::json!({
            "type": "minecraft:jigsaw", "biomes": "minecraft:plains", "step": "raw_generation",
            "start_pool": "minecraft:empty", "start_height": {"absolute": 0}, "size": 1,
            "terrain_adaptation": "beard_thin", "use_expansion_hack": false,
            "max_distance_from_center": {"horizontal": 116, "vertical": 4064}
        });
        let parse = |json| serde_json::from_value::<FabricStructure>(json).unwrap();
        parse(json.clone()).validate().unwrap();
        for (value, expected) in [
            (serde_json::json!(13), (13, 13)),
            (serde_json::json!({"horizontal":13}), (13, 4064)),
            (serde_json::json!({"horizontal":13,"vertical":2}), (13, 2)),
        ] {
            let distance: JigsawDistance = serde_json::from_value(value).unwrap();
            assert_eq!(distance.axes(), expected);
        }
        json["max_distance_from_center"]["vertical"] = 4065.into();
        assert!(parse(json.clone()).validate().is_err());
        json["max_distance_from_center"] = serde_json::json!({"horizontal":117});
        assert!(parse(json).validate().is_err());
    }

    #[test]
    fn reads_and_normalizes_pool_aliases() {
        let definition = |aliases| {
            let mut json = serde_json::json!({
                "type": "minecraft:jigsaw", "biomes": "minecraft:plains", "step": "surface_structures",
                "start_pool": "minecraft:empty", "start_height": {"absolute": 0}, "size": 1,
                "max_distance_from_center": 80, "use_expansion_hack": false
            });
            json["pool_aliases"] = aliases;
            serde_json::from_value::<FabricStructure>(json).unwrap()
        };
        let mut structure = definition(serde_json::json!([
            {"type": "minecraft:direct", "alias": "a", "target": "example:b"},
            {"type": "random", "alias": "example:c", "targets": [{"data": "d", "weight": 2}]},
            {"type": "minecraft:random_group", "groups": [{"weight": 1, "data": [
                {"type": "minecraft:direct", "alias": "e", "target": "f"}]}]}
        ]));
        structure.validate().unwrap();
        let FabricStructure::Jigsaw(structure) = structure else {
            panic!("a jigsaw structure");
        };
        assert!(
            matches!(&structure.pool_aliases[0], PoolAlias::Direct { alias, target }
            if alias == "minecraft:a" && target == "example:b")
        );
        assert!(
            matches!(&structure.pool_aliases[1], PoolAlias::Random { targets, .. }
            if targets[0].data == "minecraft:d" && targets[0].weight == 2)
        );
        assert!(
            matches!(&structure.pool_aliases[2], PoolAlias::RandomGroup { groups }
            if matches!(&groups[0].data[0], PoolAlias::Direct { target, .. } if target == "minecraft:f"))
        );
        let mut bad = definition(serde_json::json!([
            {"type": "minecraft:direct", "alias": "Bad Id", "target": "f"}]));
        assert!(bad.validate().is_err());
    }

    #[test]
    fn reads_jigsaw_structures_in_raw_generation() {
        let mut definition: FabricStructure = serde_json::from_str(
            r##"{"type":"minecraft:jigsaw","biomes":"#example:allowed","step":"raw_generation",
                "start_pool":"minecraft:empty","start_height":{"absolute":0},"size":1,
                "max_distance_from_center":128,"use_expansion_hack":false}"##,
        )
        .unwrap();
        definition.validate().unwrap();
        let FabricStructure::Jigsaw(structure) = definition else {
            panic!("a jigsaw structure");
        };
        assert!(matches!(structure.step, DecorationStep::RawGeneration));
    }

    #[test]
    fn reads_a_repurposed_mansion_ignoring_the_fields_its_codec_lacks() {
        let mut mansion: FabricStructure = serde_json::from_str(
            r##"{"type":"repurposed_structures:mansion_structure","mansion_type":"Birch",
                "foundation_block":{"id":"minecraft:dark_oak_wood","properties":{"axis":"y"}},
                "biomes":"#repurposed_structures:has_structure/mansions/birch",
                "step":"surface_structures","terrain_adaptation":"none",
                "project_start_to_heightmap":"WORLD_SURFACE_WG","start_height":{"absolute":0},
                "spawn_overrides":{}}"##,
        )
        .unwrap();
        mansion.validate().unwrap();
        assert_eq!(mansion.start_pool(), None);
        let FabricStructure::RepurposedMansion(structure) = &mansion else {
            panic!("a mansion");
        };
        assert_eq!(structure.mansion_type, "birch");
        assert!(structure.pillar_only_to_land);
        let out_of_range = serde_json::json!({"type":"repurposed_structures:mansion_structure",
            "mansion_type":"oak","foundation_block":{"id":"minecraft:cobblestone"},
            "biomes":"#minecraft:is_forest","step":"surface_structures","valid_biome_radius_check":0});
        assert!(serde_json::from_value::<FabricStructure>(out_of_range).unwrap().validate().is_err());
    }

    #[test]
    fn reads_a_structure_height_relative_to_sea_level() {
        let height: StartHeight = serde_json::from_str(r#"{"relative_to_sea_level":-5}"#).unwrap();
        let StartHeight::Anchor(anchor) = height else {
            panic!("expected a constant height anchor");
        };
        anchor.validate().unwrap();
        let anchor = pumpkin_util::y_offset::YOffset::from(anchor);
        assert_eq!(anchor.resolve_y(0, 128, 22), 17);
        assert_eq!(anchor.resolve_y(0, 128, 80), 75);
    }
}

/// Vanilla `DimensionPadding.CODEC`: one number for both sides, or `bottom` and `top`.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(untagged)]
pub enum DimensionPadding {
    Both(i32),
    Sides {
        #[serde(default)]
        bottom: i32,
        #[serde(default)]
        top: i32,
    },
}

impl DimensionPadding {
    /// `(bottom, top)`.
    #[must_use]
    pub const fn sides(self) -> (i32, i32) {
        match self {
            Self::Both(padding) => (padding, padding),
            Self::Sides { bottom, top } => (bottom, top),
        }
    }
}

use serde::{Deserialize, Serialize};

use super::tags::valid_resource_id;
use crate::Result;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FabricStructureSet {
    #[serde(skip)]
    pub name: String,
    pub structures: Vec<WeightedStructure>,
    pub placement: Placement,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WeightedStructure {
    pub structure: String,
    pub weight: u32,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    #[serde(rename = "type")]
    kind: PlacementKind,
    pub salt: i64,
    pub spacing: i32,
    pub separation: i32,
    pub spread_type: Option<SpreadType>,
    pub frequency: Option<f32>,
    pub frequency_reduction_method: Option<FrequencyReduction>,
    pub exclusion_zone: Option<Exclusion>,
}

#[derive(Deserialize, Serialize)]
enum PlacementKind {
    #[serde(rename = "minecraft:random_spread", alias = "random_spread")]
    RandomSpread,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SpreadType {
    Linear,
    Triangular,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FrequencyReduction {
    Default,
    #[serde(rename = "legacy_type_1")]
    LegacyType1,
    #[serde(rename = "legacy_type_2")]
    LegacyType2,
    #[serde(rename = "legacy_type_3")]
    LegacyType3,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Exclusion {
    pub other_set: String,
    pub chunk_count: i32,
}

impl FabricStructureSet {
    pub(super) fn validate(&self) -> Result<()> {
        let placement = &self.placement;
        if !(1..=4096).contains(&placement.spacing)
            || placement.separation < 0
            || placement.separation >= placement.spacing
        {
            return Err("se requiere 0 <= separation < spacing <= 4096".into());
        }
        if (placement.salt as i32) < 0
            || placement
                .frequency
                .is_some_and(|f| !(0.0..=1.0).contains(&f))
        {
            return Err("salt o frequency fuera del rango de Java".into());
        }
        if let Some(exclusion) = &placement.exclusion_zone
            && (!(1..=16).contains(&exclusion.chunk_count)
                || !valid_resource_id(&exclusion.other_set))
        {
            return Err("exclusion_zone requiere un conjunto y un rango entre 1 y 16".into());
        }
        let total: u64 = self
            .structures
            .iter()
            .map(|entry| u64::from(entry.weight))
            .sum();
        if self.structures.is_empty()
            || total > i32::MAX as u64
            || self
                .structures
                .iter()
                .any(|entry| entry.weight == 0 || !valid_resource_id(&entry.structure))
        {
            return Err("structures requiere identificadores válidos y pesos positivos".into());
        }
        Ok(())
    }
}

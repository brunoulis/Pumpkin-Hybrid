use serde::{Deserialize, Serialize};

use super::{jigsaw_structure::BiomeSelection, tags::valid_resource_id};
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
    pub kind: PlacementKind,
    pub salt: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spacing: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub separation: Option<i32>,
    pub spread_type: Option<SpreadType>,
    pub frequency: Option<f32>,
    pub frequency_reduction_method: Option<FrequencyReduction>,
    pub exclusion_zone: Option<Exclusion>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distance: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spread: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preferred_biomes: Option<BiomeSelection>,
    #[serde(default, skip_serializing_if = "is_origin")]
    pub locate_offset: [i32; 3],
}

fn is_origin(offset: &[i32; 3]) -> bool {
    *offset == [0; 3]
}

#[derive(Deserialize, Serialize)]
pub enum PlacementKind {
    #[serde(rename = "minecraft:random_spread", alias = "random_spread")]
    RandomSpread,
    #[serde(rename = "minecraft:concentric_rings", alias = "concentric_rings")]
    ConcentricRings,
    #[serde(rename = "minecraft:dimension_origin", alias = "dimension_origin")]
    DimensionOrigin,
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
        // `Vec3i.offsetCodec(16)`.
        if placement
            .locate_offset
            .iter()
            .any(|axis| !(-16..=16).contains(axis))
        {
            return Err("locate_offset fuera de -16..=16".into());
        }
        match placement.kind {
            PlacementKind::RandomSpread => {
                let (Some(spacing), Some(separation)) = (placement.spacing, placement.separation)
                else {
                    return Err("random_spread requiere spacing y separation".into());
                };
                if !(1..=4096).contains(&spacing) || separation < 0 || separation >= spacing {
                    return Err("se requiere 0 <= separation < spacing <= 4096".into());
                }
                if placement.distance.is_some()
                    || placement.spread.is_some()
                    || placement.count.is_some()
                    || placement.preferred_biomes.is_some()
                {
                    return Err("campos de concentric_rings en random_spread".into());
                }
            }
            PlacementKind::ConcentricRings => {
                if !placement
                    .distance
                    .is_some_and(|value| (0..=1023).contains(&value))
                    || !placement
                        .spread
                        .is_some_and(|value| (0..=1023).contains(&value))
                    || !placement
                        .count
                        .is_some_and(|value| (1..=4095).contains(&value))
                {
                    return Err("concentric_rings requiere distance y spread en 0..=1023 y count en 1..=4095".into());
                }
                let allowed = match &placement.preferred_biomes {
                    Some(BiomeSelection::Id(id)) => {
                        valid_resource_id(id.strip_prefix('#').unwrap_or(id))
                    }
                    Some(BiomeSelection::List(ids)) => ids.iter().all(|id| valid_resource_id(id)),
                    None => false,
                };
                if !allowed {
                    return Err("concentric_rings requiere preferred_biomes válido".into());
                }
                if placement.spacing.is_some()
                    || placement.separation.is_some()
                    || placement.spread_type.is_some()
                {
                    return Err("campos de random_spread en concentric_rings".into());
                }
            }
            PlacementKind::DimensionOrigin => {
                if placement.spacing.is_some()
                    || placement.separation.is_some()
                    || placement.spread_type.is_some()
                    || placement.distance.is_some()
                    || placement.spread.is_some()
                    || placement.count.is_some()
                    || placement.preferred_biomes.is_some()
                    || placement.frequency.is_some()
                    || placement.frequency_reduction_method.is_some()
                    || placement.exclusion_zone.is_some()
                {
                    return Err("dimension_origin solo admite salt opcional".into());
                }
            }
        }
        if (placement.salt.is_none() && !matches!(placement.kind, PlacementKind::DimensionOrigin))
            || placement.salt.is_some_and(|salt| (salt as i32) < 0)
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_dimension_origin_without_grid_parameters() {
        for placement in [
            json!({"type":"minecraft:dimension_origin","salt":0}),
            json!({"type":"minecraft:dimension_origin"}),
        ] {
            let set: FabricStructureSet = serde_json::from_value(json!({
                "structures":[{"structure":"example:island","weight":1}],
                "placement": placement
            }))
            .unwrap();
            set.validate().unwrap();
        }
    }

    #[test]
    fn reads_concentric_rings_with_biome_lists_and_keeps_random_spread_serialization() {
        let parse = |placement| {
            serde_json::from_value::<FabricStructureSet>(json!({
                "structures":[{"structure":"example:island","weight":1}],
                "placement": placement
            }))
        };
        let mut rings = json!({
            "type":"minecraft:concentric_rings","salt":10,"distance":2,"spread":300,"count":1,
            "preferred_biomes":["example:orchard","minecraft:plains"]
        });
        parse(rings.clone()).unwrap().validate().unwrap();
        rings["count"] = json!(4096);
        assert!(
            parse(rings)
                .unwrap()
                .validate()
                .unwrap_err()
                .to_string()
                .contains("count")
        );

        let random = parse(json!({
            "type":"minecraft:random_spread","salt":10,"spacing":8,"separation":3
        }))
        .unwrap();
        random.validate().unwrap();
        assert_eq!(
            serde_json::to_string(&random.placement).unwrap(),
            r#"{"type":"minecraft:random_spread","salt":10,"spacing":8,"separation":3,"spread_type":null,"frequency":null,"frequency_reduction_method":null,"exclusion_zone":null}"#
        );
    }
}

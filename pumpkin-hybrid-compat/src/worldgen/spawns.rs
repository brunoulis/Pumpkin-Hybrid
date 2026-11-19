use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

use super::tags::valid_resource_id;
use crate::Result;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MobSpawns {
    #[serde(default)]
    pub spawns_by_category: BTreeMap<SpawnCategory, Vec<Spawn>>,
    #[serde(default)]
    pub spawn_costs: BTreeMap<String, SpawnCost>,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum SpawnCategory {
    Monster,
    Creature,
    Ambient,
    Axolotls,
    UndergroundWaterCreature,
    WaterCreature,
    WaterAmbient,
    Misc,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spawn {
    #[serde(rename = "type")]
    pub entity: String,
    pub weight: u32,
    count: Count,
}

impl Spawn {
    pub fn count_bounds(&self) -> (i32, i32) {
        match self.count {
            Count::Constant(value) => (value, value),
            Count::Provider(CountProvider::Uniform {
                min_inclusive,
                max_inclusive,
            }) => (min_inclusive, max_inclusive),
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Count {
    Constant(i32),
    Provider(CountProvider),
}

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
enum CountProvider {
    #[serde(rename = "minecraft:uniform", alias = "uniform")]
    Uniform {
        min_inclusive: i32,
        max_inclusive: i32,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpawnCost {
    pub energy_budget: f64,
    pub charge: f64,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Attribute {
    Overlay(Overlay),
    Direct(MobSpawns),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Overlay {
    modifier: Modifier,
    argument: MobSpawns,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Modifier {
    Overlay,
}

impl MobSpawns {
    pub(super) fn parse(value: Value) -> Result<Self> {
        let rules = match serde_json::from_value(value)? {
            Attribute::Direct(rules) => rules,
            Attribute::Overlay(Overlay {
                modifier: Modifier::Overlay,
                argument,
            }) => argument,
        };
        for group in rules.spawns_by_category.values() {
            let mut total = 0u64;
            for mob in group {
                if !valid_resource_id(&mob.entity) {
                    return Err(format!("identificador de entidad inválido {}", mob.entity).into());
                }
                let (min, max) = mob.count_bounds();
                if min < 0 || max < min {
                    return Err(format!(
                        "{}: count requiere 0 <= min_inclusive <= max_inclusive",
                        mob.entity
                    )
                    .into());
                }
                total += u64::from(mob.weight);
            }
            if total > i32::MAX as u64 {
                return Err("la suma de pesos supera el máximo de Java".into());
            }
        }
        for (entity, cost) in &rules.spawn_costs {
            if !valid_resource_id(entity)
                || !cost.energy_budget.is_finite()
                || !cost.charge.is_finite()
            {
                return Err(
                    format!("{entity}: tipo de entidad o coste de aparición inválido").into(),
                );
            }
        }
        Ok(rules)
    }
}

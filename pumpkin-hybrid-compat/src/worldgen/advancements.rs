use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

use super::tags::valid_resource_id;
use crate::Result;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FabricAdvancement {
    pub parent: Option<String>,
    pub criteria: BTreeMap<String, Criterion>,
    pub requirements: Option<Vec<Vec<String>>>,
    pub display: Option<Display>,
    #[serde(default)]
    pub rewards: Rewards,
    #[serde(default)]
    pub sends_telemetry_event: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Display {
    pub title: Translation,
    pub description: Translation,
    pub icon: Icon,
    #[serde(default)]
    pub frame: Frame,
    pub background: Option<String>,
    #[serde(default = "enabled")]
    pub show_toast: bool,
    #[serde(default = "enabled")]
    pub announce_to_chat: bool,
    #[serde(default)]
    pub hidden: bool,
}

fn enabled() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Translation {
    pub translate: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Icon {
    pub id: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Frame {
    #[default]
    Task,
    Goal,
    Challenge,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Rewards {
    #[serde(default)]
    pub experience: i32,
}

#[derive(Deserialize)]
#[serde(tag = "trigger", deny_unknown_fields)]
pub enum Criterion {
    #[serde(rename = "minecraft:location", alias = "location")]
    Location { conditions: LocationConditions },
    #[serde(rename = "minecraft:impossible", alias = "impossible")]
    Impossible {},
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocationConditions {
    pub player: PlayerCondition,
}

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum PlayerCondition {
    #[serde(rename = "minecraft:location_check", alias = "location_check")]
    LocationCheck { predicate: Location },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Location {
    pub biomes: Option<String>,
    pub dimension: Option<String>,
}

impl FabricAdvancement {
    pub(super) fn validate(&self) -> Result<()> {
        if self.criteria.is_empty() || self.criteria.keys().any(String::is_empty) {
            return Err("criteria requiere nombres no vacíos".into());
        }
        if let Some(groups) = &self.requirements {
            let criteria: BTreeSet<_> = self.criteria.keys().collect();
            let required: BTreeSet<_> = groups.iter().flatten().collect();
            if groups.iter().any(Vec::is_empty) || required != criteria {
                return Err("requirements debe incluir todos los criterios declarados".into());
            }
        }
        if self
            .parent
            .as_deref()
            .is_some_and(|id| !valid_resource_id(id))
            || self.rewards.experience < 0
        {
            return Err("parent o rewards.experience inválido".into());
        }
        if let Some(display) = &self.display
            && (!valid_resource_id(&display.icon.id)
                || display
                    .background
                    .as_deref()
                    .is_some_and(|id| !valid_resource_id(id)))
        {
            return Err("display contiene un identificador de recurso inválido".into());
        }
        for (name, criterion) in &self.criteria {
            if let Criterion::Location { conditions } = criterion {
                let PlayerCondition::LocationCheck { predicate } = &conditions.player;
                if predicate.biomes.as_deref().is_some_and(|biome| {
                    !valid_resource_id(biome.strip_prefix('#').unwrap_or(biome))
                }) || predicate
                    .dimension
                    .as_deref()
                    .is_some_and(|id| !valid_resource_id(id))
                {
                    return Err(format!("criteria.{name}: bioma o dimensión inválidos").into());
                }
            }
        }
        Ok(())
    }
}

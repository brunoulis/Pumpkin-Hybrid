use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

use crate::Result;

/// Effect components the engine applies for a datapack enchantment.
const SUPPORTED_EFFECTS: &[&str] = &[
    "minecraft:attributes",
    "minecraft:crossbow_charge_time",
    "minecraft:damage",
    "minecraft:damage_immunity",
    "minecraft:damage_protection",
    "minecraft:hit_block",
    "minecraft:item_damage",
    "minecraft:location_changed",
    "minecraft:post_attack",
    "minecraft:prevent_armor_change",
    "minecraft:prevent_equipment_drop",
    "minecraft:projectile_count",
    "minecraft:projectile_piercing",
    "minecraft:projectile_spawned",
    "minecraft:projectile_spread",
    "minecraft:tick",
];

/// Value effects the engine applies without checking requirements, so entries must have none.
const UNCONDITIONAL_EFFECTS: &[&str] = &[
    "minecraft:projectile_count",
    "minecraft:projectile_piercing",
    "minecraft:projectile_spread",
];

/// Effect components whose value is a unit (`{}`), not a list.
const UNIT_EFFECTS: &[&str] = &[
    "minecraft:prevent_armor_change",
    "minecraft:prevent_equipment_drop",
];

const SLOTS: &[&str] = &[
    "any", "hand", "mainhand", "offhand", "armor", "feet", "legs", "chest", "head", "body",
    "saddle",
];

/// An `enchantment/` registry entry with the fields of the Minecraft 26.3 codec. Only the
/// effect components in [`SUPPORTED_EFFECTS`] are accepted, so a loaded enchantment does what
/// its data says.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FabricEnchantment {
    pub description: Value,
    pub supported_items: HolderSet,
    pub primary_items: Option<HolderSet>,
    pub exclusive_set: Option<HolderSet>,
    pub weight: i32,
    pub max_level: i32,
    pub min_cost: EnchantmentCost,
    pub max_cost: EnchantmentCost,
    pub anvil_cost: i32,
    pub slots: Vec<String>,
    #[serde(default)]
    pub effects: BTreeMap<String, Value>,
    /// The entry as read, sent to clients in the registry data.
    #[serde(skip)]
    pub raw: Value,
}

/// A registry holder set: one id, a `#tag`, or a list of ids.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum HolderSet {
    One(String),
    Many(Vec<String>),
}

impl HolderSet {
    #[must_use]
    pub fn entries(&self) -> &[String] {
        match self {
            Self::One(entry) => std::slice::from_ref(entry),
            Self::Many(entries) => entries,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnchantmentCost {
    pub base: i32,
    pub per_level_above_first: i32,
}

impl FabricEnchantment {
    pub(super) fn parse(namespace: &str, bytes: &[u8]) -> Result<Self> {
        if namespace == "minecraft" {
            return Err("se requiere un encantamiento con namespace propio".into());
        }
        let raw: Value = serde_json::from_slice(bytes)?;
        let mut enchantment: Self = serde_json::from_value(raw.clone())?;
        enchantment.raw = raw;
        enchantment.validate()?;
        Ok(enchantment)
    }

    /// The entries of a list-valued effect component.
    #[must_use]
    pub fn effect_list(&self, kind: &str) -> Option<&Vec<Value>> {
        self.effects.get(kind).and_then(Value::as_array)
    }

    /// Whether a unit effect component (`prevent_equipment_drop`, ...) is present.
    #[must_use]
    pub fn has_unit_effect(&self, kind: &str) -> bool {
        self.effects.contains_key(kind)
    }

    /// The translation key the server names the enchantment with.
    #[must_use]
    pub fn translation_key(&self) -> Option<&str> {
        self.description.get("translate").and_then(Value::as_str)
    }

    fn validate(&self) -> Result<()> {
        if self.translation_key().is_none() {
            return Err("description requiere una clave translate".into());
        }
        // The codec bounds of `Enchantment.EnchantmentDefinition`.
        if !(1..=1024).contains(&self.weight)
            || !(1..=255).contains(&self.max_level)
            || self.anvil_cost < 0
        {
            return Err("weight, max_level o anvil_cost fuera del rango vanilla".into());
        }
        if self.slots.is_empty() || !self.slots.iter().all(|slot| SLOTS.contains(&slot.as_str())) {
            return Err("slots requiere ranuras de equipo vanilla".into());
        }
        for set in [
            Some(&self.supported_items),
            self.primary_items.as_ref(),
            self.exclusive_set.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            if set.entries().is_empty()
                || set
                    .entries()
                    .iter()
                    .any(|entry| !entry.trim_start_matches('#').contains(':'))
            {
                return Err("los conjuntos requieren identificadores completos".into());
            }
        }
        if let Some(effect) = self
            .effects
            .keys()
            .find(|key| !SUPPORTED_EFFECTS.contains(&key.as_str()))
        {
            return Err(format!("efecto de encantamiento {effect} fuera del contrato").into());
        }
        for (kind, value) in &self.effects {
            if UNIT_EFFECTS.contains(&kind.as_str()) {
                if value.as_object().is_none_or(|unit| !unit.is_empty()) {
                    return Err(format!("{kind} requiere un objeto vacío").into());
                }
                continue;
            }
            if kind == "minecraft:crossbow_charge_time" {
                if value.get("type").is_none() {
                    return Err(format!("{kind} requiere un efecto de valor").into());
                }
                continue;
            }
            let Some(entries) = value.as_array() else {
                return Err(format!("{kind} requiere una lista de efectos").into());
            };
            if UNCONDITIONAL_EFFECTS.contains(&kind.as_str())
                && entries
                    .iter()
                    .any(|entry| entry.get("requirements").is_some())
            {
                return Err(format!("{kind} con requirements fuera del contrato").into());
            }
            for entry in entries {
                let valid = if kind == "minecraft:attributes" {
                    ["id", "attribute", "amount", "operation"]
                        .iter()
                        .all(|field| entry.get(field).is_some())
                        && entry["operation"].as_str().is_some_and(|operation| {
                            matches!(
                                operation,
                                "add_value" | "add_multiplied_base" | "add_multiplied_total"
                            )
                        })
                } else if kind == "minecraft:post_attack" {
                    let target = |field: &str| {
                        entry[field].as_str().is_some_and(|target| {
                            matches!(target, "attacker" | "damaging_entity" | "victim")
                        })
                    };
                    // The engine runs post-attack effects of the attacker's and the victim's
                    // equipment; a projectile's own enchantments are not reached here.
                    entry.get("effect").is_some()
                        && entry["enchanted"]
                            .as_str()
                            .is_some_and(|target| matches!(target, "attacker" | "victim"))
                        && target("affected")
                } else {
                    entry.get("effect").is_some()
                };
                if !entry.is_object() || !valid {
                    return Err(format!("{kind}: entrada de efecto fuera del contrato").into());
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_damage_enchantments_and_rejects_unsupported_effects() {
        let json = br##"{"description":{"translate":"enchantment.dnt.illagers_bane","fallback":"Illager's Bane"},
            "supported_items":"#minecraft:enchantable/sharp_weapon","exclusive_set":"#minecraft:exclusive_set/damage",
            "weight":2,"max_level":5,"min_cost":{"base":5,"per_level_above_first":8},
            "max_cost":{"base":25,"per_level_above_first":8},"anvil_cost":4,"slots":["mainhand"],
            "effects":{"minecraft:damage":[{"effect":{"type":"minecraft:add","value":{"type":"minecraft:linear","base":2.5,"per_level_above_first":2.5}},
                "requirements":{"condition":"minecraft:entity_properties","entity":"this","predicate":{"type":"#minecraft:illager"}}}]}}"##;
        let enchantment = FabricEnchantment::parse("nova_structures", json).unwrap();
        assert_eq!(
            enchantment.translation_key(),
            Some("enchantment.dnt.illagers_bane")
        );
        assert_eq!(enchantment.raw["weight"], 2);
        assert!(FabricEnchantment::parse("minecraft", json).is_err());
        let attributes = String::from_utf8_lossy(json).replace(
            r#""minecraft:damage":[{"effect""#,
            r#""minecraft:attributes":[{"id":"nova:reach","attribute":"minecraft:entity_interaction_range","amount":0.5,"operation":"add_value"}],"minecraft:damage":[{"effect""#,
        );
        assert!(FabricEnchantment::parse("nova_structures", attributes.as_bytes()).is_ok());
        let tick = String::from_utf8_lossy(json)
            .replace("minecraft:damage", "minecraft:crossbow_charge_time");
        let error = FabricEnchantment::parse("nova_structures", tick.as_bytes()).unwrap_err();
        assert!(
            error.to_string().contains("minecraft:crossbow_charge_time"),
            "{error}"
        );
        let bad_weight = String::from_utf8_lossy(json).replace("\"weight\":2", "\"weight\":0");
        assert!(FabricEnchantment::parse("nova_structures", bad_weight.as_bytes()).is_err());
    }
}

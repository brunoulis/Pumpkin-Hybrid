//! Datapack enchantments: their engine definitions, installed after the vanilla registry, and
//! the registry entries clients receive.
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use pumpkin_data::{
    Enchantment,
    enchantment::{
        AttributeModifierSlot, ConditionalEffect, Cost, EnchantmentAttributeEffect,
        EnchantmentEffects, EnchantmentValueEffect, LevelBasedValue,
    },
    item::Item,
    registry::RegistryEntryData,
    tag::{RegistryKey, Tag, get_tag_ids, get_tag_values},
};
use pumpkin_hybrid_compat::{
    Result,
    worldgen::{FabricEnchantment, HolderSet},
};
use serde_json::Value;

fn leak<T>(value: T) -> &'static T {
    Box::leak(Box::new(value))
}

fn leak_str(value: &str) -> &'static str {
    value.to_owned().leak()
}

/// An item holder set as a tag: a vanilla `#tag`, or the listed items.
fn item_set(set: &HolderSet) -> Result<&'static Tag> {
    if let [entry] = set.entries()
        && let Some(name) = entry.strip_prefix('#')
    {
        let values = get_tag_values(RegistryKey::Item, name)
            .ok_or_else(|| format!("etiqueta de ítems {entry} desconocida"))?;
        let ids = get_tag_ids(RegistryKey::Item, name).unwrap_or_default();
        return Ok(leak((values, ids, leak_str(name))));
    }
    let mut names = Vec::new();
    let mut ids = Vec::new();
    for entry in set.entries() {
        let item = Item::from_registry_key(entry)
            .ok_or_else(|| format!("ítem {entry} desconocido o etiqueta en una lista"))?;
        names.push(leak_str(entry));
        ids.push(item.id);
    }
    Ok(leak((&*names.leak(), &*ids.leak(), "")))
}

/// An enchantment holder set: a `#tag` (vanilla members here, runtime ones through the dynamic
/// tag of the same name) or listed enchantments, with their future ids.
fn enchantment_set(set: &HolderSet, ids: &BTreeMap<String, u8>) -> Result<&'static Tag> {
    if let [entry] = set.entries()
        && let Some(name) = entry.strip_prefix('#')
    {
        let values = get_tag_values(RegistryKey::Enchantment, name).unwrap_or_default();
        let members = get_tag_ids(RegistryKey::Enchantment, name).unwrap_or_default();
        return Ok(leak((values, members, leak_str(name))));
    }
    let mut names = Vec::new();
    let mut members = Vec::new();
    for entry in set.entries() {
        let id = Enchantment::from_name(entry)
            .map(|enchantment| enchantment.id)
            .or_else(|| ids.get(entry).copied())
            .ok_or_else(|| format!("encantamiento {entry} desconocido"))?;
        names.push(leak_str(entry));
        members.push(u16::from(id));
    }
    Ok(leak((&*names.leak(), &*members.leak(), "")))
}

fn slot(name: &str) -> AttributeModifierSlot {
    match name {
        "mainhand" => AttributeModifierSlot::MainHand,
        "offhand" => AttributeModifierSlot::OffHand,
        "hand" => AttributeModifierSlot::Hand,
        "feet" => AttributeModifierSlot::Feet,
        "legs" => AttributeModifierSlot::Legs,
        "chest" => AttributeModifierSlot::Chest,
        "head" => AttributeModifierSlot::Head,
        "armor" => AttributeModifierSlot::Armor,
        "body" => AttributeModifierSlot::Body,
        "saddle" => AttributeModifierSlot::Saddle,
        // The compatibility contract only admits vanilla slot names.
        _ => AttributeModifierSlot::Any,
    }
}

fn number(value: &Value, field: &str) -> Result<f32> {
    value
        .get(field)
        .and_then(Value::as_f64)
        .map(|number| number as f32)
        .ok_or_else(|| format!("valor por nivel sin {field}").into())
}

/// Vanilla `LevelBasedValue.CODEC`: a constant or one of the five typed forms.
fn level_based(value: &Value) -> Result<LevelBasedValue> {
    if let Some(constant) = value.as_f64() {
        return Ok(LevelBasedValue::Constant(constant as f32));
    }
    let kind = value
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    Ok(match kind.strip_prefix("minecraft:").unwrap_or(kind) {
        "linear" => LevelBasedValue::Linear {
            base: number(value, "base")?,
            per_level_above_first: number(value, "per_level_above_first")?,
        },
        "clamped" => LevelBasedValue::Clamped {
            value: leak(level_based(&value["value"])?),
            min: number(value, "min")?,
            max: number(value, "max")?,
        },
        "fraction" => LevelBasedValue::Fraction {
            numerator: leak(level_based(&value["numerator"])?),
            denominator: leak(level_based(&value["denominator"])?),
        },
        "levels_squared" => LevelBasedValue::LevelsSquared {
            added: number(value, "added")?,
        },
        "lookup" => LevelBasedValue::Lookup {
            values: value["values"]
                .as_array()
                .ok_or("lookup sin values")?
                .iter()
                .map(|entry| entry.as_f64().map(|number| number as f32))
                .collect::<Option<Vec<_>>>()
                .ok_or("lookup requiere números")?
                .leak(),
            fallback: leak(level_based(&value["fallback"])?),
        },
        _ => return Err(format!("valor por nivel {kind} fuera del contrato").into()),
    })
}

fn value_effect(value: &Value) -> Result<EnchantmentValueEffect> {
    let kind = value
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    Ok(match kind.strip_prefix("minecraft:").unwrap_or(kind) {
        "add" => EnchantmentValueEffect::Add(level_based(&value["value"])?),
        "multiply" => EnchantmentValueEffect::Multiply(level_based(&value["factor"])?),
        "set" => EnchantmentValueEffect::Set(level_based(&value["value"])?),
        "remove_binomial" => EnchantmentValueEffect::RemoveBinomial(level_based(&value["chance"])?),
        _ => return Err(format!("efecto de valor {kind} fuera del contrato").into()),
    })
}

fn value_effects(
    entries: Option<&Vec<Value>>,
) -> Result<&'static [ConditionalEffect<EnchantmentValueEffect>]> {
    let Some(entries) = entries else {
        return Ok(&[]);
    };
    let effects = entries
        .iter()
        .map(|entry| {
            let dynamic_requirements = entry
                .get("requirements")
                .map(|requirements| {
                    pumpkin_util::loot_table::parser::parse_condition(requirements)
                        .map(leak)
                        .ok_or("requisito de encantamiento fuera del contrato")
                })
                .transpose()?;
            Ok(ConditionalEffect {
                effect: value_effect(&entry["effect"])?,
                requirements: None,
                dynamic_requirements,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(effects.leak())
}

fn attribute_effects(
    entries: Option<&Vec<Value>>,
) -> Result<&'static [EnchantmentAttributeEffect]> {
    let Some(entries) = entries else {
        return Ok(&[]);
    };
    let effects = entries
        .iter()
        .map(|entry| {
            let attribute = entry["attribute"].as_str().unwrap_or_default();
            let attribute = pumpkin_data::attributes::Attributes::ALL
                .iter()
                .find(|known| {
                    known.name == attribute || known.name == format!("minecraft:{attribute}")
                })
                .ok_or_else(|| format!("atributo {attribute} desconocido"))?;
            let operation = match entry["operation"].as_str() {
                Some("add_value") => pumpkin_data::data_component_impl::Operation::AddValue,
                Some("add_multiplied_base") => {
                    pumpkin_data::data_component_impl::Operation::AddMultipliedBase
                }
                _ => pumpkin_data::data_component_impl::Operation::AddMultipliedTotal,
            };
            Ok(EnchantmentAttributeEffect {
                id: leak_str(entry["id"].as_str().ok_or("atributo sin id")?),
                attribute,
                amount: level_based(&entry["amount"])?,
                operation,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(effects.leak())
}

fn definition(
    name: &str,
    source: &FabricEnchantment,
    ids: &BTreeMap<String, u8>,
) -> Result<Enchantment> {
    let cost = |cost: pumpkin_hybrid_compat::worldgen::EnchantmentCost| Cost {
        base: cost.base,
        per_level_above_first: cost.per_level_above_first,
    };
    Ok(Enchantment {
        // `install_dynamic` assigns the id from the position.
        id: 0,
        name: leak_str(name),
        registry_key: leak_str(name),
        description: leak_str(
            source
                .translation_key()
                .ok_or("description sin translate")?,
        ),
        anvil_cost: u32::try_from(source.anvil_cost).map_err(|_| "anvil_cost negativo")?,
        supported_items: item_set(&source.supported_items)?,
        primary_items: source.primary_items.as_ref().map(item_set).transpose()?,
        exclusive_set: source
            .exclusive_set
            .as_ref()
            .map(|set| enchantment_set(set, ids))
            .transpose()?,
        max_level: source.max_level,
        slots: source
            .slots
            .iter()
            .map(|name| slot(name))
            .collect::<Vec<_>>()
            .leak(),
        weight: source.weight,
        min_cost: cost(source.min_cost),
        max_cost: cost(source.max_cost),
        effects: EnchantmentEffects {
            damage: value_effects(source.effects.get("minecraft:damage"))?,
            attributes: attribute_effects(source.effects.get("minecraft:attributes"))?,
            ..EnchantmentEffects::EMPTY
        },
    })
}

/// Installs the JAR enchantments and returns their registry entries for the client sync.
pub(super) fn install(
    jars: Vec<(PathBuf, BTreeMap<String, FabricEnchantment>)>,
) -> Result<HashMap<String, RegistryEntryData>> {
    let mut all = BTreeMap::new();
    for (jar, enchantments) in jars {
        for (name, enchantment) in enchantments {
            if all
                .insert(name.clone(), (jar.clone(), enchantment))
                .is_some()
            {
                return Err(format!("{}: encantamiento {name} duplicado", jar.display()).into());
            }
        }
    }
    if all.is_empty() {
        return Ok(HashMap::new());
    }
    // `install_dynamic` numbers them in this (sorted) order after the vanilla registry.
    let ids = all
        .keys()
        .enumerate()
        .map(|(index, name)| {
            u8::try_from(Enchantment::ALL.len() + index)
                .map(|id| (name.clone(), id))
                .map_err(|_| "demasiados encantamientos".into())
        })
        .collect::<Result<BTreeMap<_, _>>>()?;
    let definitions = all
        .iter()
        .map(|(name, (jar, source))| {
            definition(name, source, &ids)
                .map_err(|error| format!("{}: encantamiento {name}: {error}", jar.display()).into())
        })
        .collect::<Result<Vec<_>>>()?;
    Enchantment::install_dynamic(definitions)?;
    println!("Encantamientos Fabric: {}", all.len());
    Ok(all
        .into_iter()
        .map(|(name, (_, source))| {
            let entry = RegistryEntryData {
                entry_id: name.clone(),
                data: Some(
                    pumpkin_core::data::datapack::dynamic_registry_loader::json_to_registry_nbt_bytes(
                        &source.raw,
                    ),
                ),
            };
            (name, entry)
        })
        .collect())
}

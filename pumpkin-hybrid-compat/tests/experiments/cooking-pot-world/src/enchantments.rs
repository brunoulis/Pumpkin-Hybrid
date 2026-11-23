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
        // A JAR's own item tag has no generated members; `can_enchant` reads it at runtime.
        let values = get_tag_values(RegistryKey::Item, name).unwrap_or_default();
        let ids = get_tag_ids(RegistryKey::Item, name).unwrap_or_default();
        if values.is_empty() && name.starts_with("minecraft:") {
            return Err(format!("etiqueta de ítems {entry} desconocida").into());
        }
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

fn bare(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

fn text<'a>(value: &'a Value, field: &str) -> Result<&'a str> {
    value
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("efecto sin {field}").into())
}

fn damage_type(value: &Value) -> Result<Option<&'static pumpkin_data::damage::DamageType>> {
    value
        .get("damage_type")
        .and_then(Value::as_str)
        .map(|name| {
            pumpkin_data::damage::DamageType::from_name(bare(name))
                .map(leak)
                .ok_or_else(|| format!("tipo de daño {name} desconocido").into())
        })
        .transpose()
}

fn simple_particle(value: Option<&Value>) -> Result<Option<pumpkin_data::particle::Particle>> {
    let Some(value) = value else {
        return Ok(None);
    };
    let name = value
        .get("type")
        .and_then(Value::as_str)
        .or_else(|| value.as_str())
        .ok_or("partícula sin type")?;
    if value.as_object().is_some_and(|object| object.len() > 1) {
        return Err(format!("partícula {name} con opciones fuera del contrato").into());
    }
    pumpkin_data::particle::Particle::from_name(bare(name))
        .map(Some)
        .ok_or_else(|| format!("partícula {name} desconocida").into())
}

/// Vanilla `EnchantmentEntityEffect` types the engine applies, parsed like the generated data.
fn entity_effect(value: &Value) -> Result<pumpkin_data::enchantment::EnchantmentEntityEffect> {
    use pumpkin_data::enchantment::EnchantmentEntityEffect as Effect;
    let kind = value
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let number_or = |field: &str| level_based(value.get(field).unwrap_or(&Value::Null));
    Ok(match bare(kind) {
        "all_of" => Effect::AllOf(
            value["effects"]
                .as_array()
                .ok_or("all_of sin effects")?
                .iter()
                .map(entity_effect)
                .collect::<Result<Vec<_>>>()?
                .leak(),
        ),
        "ignite" => Effect::Ignite {
            duration: number_or("duration")?,
        },
        "damage_entity" => Effect::DamageEntity {
            min_damage: number_or("min_damage")?,
            max_damage: number_or("max_damage")?,
            damage_type: damage_type(value)?,
        },
        "change_item_damage" => Effect::ChangeItemDamage {
            amount: number_or("amount")?,
        },
        "play_sound" => Effect::PlaySound {
            sound: leak_str(text(value, "sound")?),
        },
        "run_function" => Effect::RunFunction {
            function: leak_str(text(value, "function")?),
        },
        "apply_exhaustion" => Effect::ApplyExhaustion {
            amount: number_or("amount")?,
        },
        "apply_mob_effect" => {
            let names: Vec<&str> = match &value["to_apply"] {
                Value::String(name) => vec![name.as_str()],
                Value::Array(names) => names.iter().filter_map(Value::as_str).collect(),
                _ => return Err("apply_mob_effect sin to_apply".into()),
            };
            Effect::ApplyMobEffect {
                to_apply: names
                    .into_iter()
                    .map(|name| {
                        pumpkin_data::effect::StatusEffect::from_name(bare(name))
                            .ok_or_else(|| format!("efecto {name} desconocido o etiqueta").into())
                    })
                    .collect::<Result<Vec<_>>>()?
                    .leak(),
                min_duration: number_or("min_duration")?,
                max_duration: number_or("max_duration")?,
                min_amplifier: number_or("min_amplifier")?,
                max_amplifier: number_or("max_amplifier")?,
            }
        }
        "summon_entity" => {
            let names: Vec<&str> = match &value["entity"] {
                Value::String(name) => vec![name.as_str()],
                Value::Array(names) => names.iter().filter_map(Value::as_str).collect(),
                _ => return Err("summon_entity sin entity".into()),
            };
            Effect::SummonEntity {
                entity_types: names
                    .into_iter()
                    .map(|name| {
                        pumpkin_data::entity::EntityType::from_name(bare(name))
                            .ok_or_else(|| format!("entidad {name} desconocida o etiqueta").into())
                    })
                    .collect::<Result<Vec<_>>>()?
                    .leak(),
                join_team: value
                    .get("join_team")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            }
        }
        "explode" => {
            let offset = |index: usize| {
                value
                    .get("offset")
                    .and_then(|offset| offset.get(index))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0)
            };
            Effect::Explode {
                attribute_to_user: value
                    .get("attribute_to_user")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                damage_type: damage_type(value)?,
                knockback_multiplier: value
                    .get("knockback_multiplier")
                    .map(level_based)
                    .transpose()?,
                immune_blocks: value
                    .get("immune_blocks")
                    .and_then(Value::as_str)
                    .map(leak_str),
                offset_x: offset(0),
                offset_y: offset(1),
                offset_z: offset(2),
                radius: number_or("radius")?,
                create_fire: value
                    .get("create_fire")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                block_interaction: leak_str(text(value, "block_interaction")?),
                small_particle: simple_particle(value.get("small_particle"))?,
                large_particle: simple_particle(value.get("large_particle"))?,
                sound: value
                    .get("sound")
                    .and_then(Value::as_str)
                    .map(|name| {
                        pumpkin_data::sound::Sound::from_name(bare(name))
                            .ok_or_else(|| format!("sonido {name} desconocido"))
                    })
                    .transpose()?,
            }
        }
        "spawn_particles" => {
            use pumpkin_data::enchantment::{PositionSource, PositionSourceType, VelocitySource};
            let position = |field: &str| -> Result<PositionSource> {
                let source = value
                    .get(field)
                    .ok_or_else(|| format!("spawn_particles sin {field}"))?;
                let source_type = match source.get("type").and_then(Value::as_str).map(bare) {
                    Some("entity_position") => PositionSourceType::EntityPosition,
                    Some("in_bounding_box") => PositionSourceType::InBoundingBox,
                    other => return Err(format!("posición {other:?} fuera del contrato").into()),
                };
                let number = |name: &str, default: f64| {
                    source.get(name).and_then(Value::as_f64).unwrap_or(default) as f32
                };
                Ok(PositionSource {
                    source_type,
                    offset: number("offset", 0.0),
                    scale: number("scale", 1.0),
                })
            };
            let float = |value: Option<&Value>| -> Result<pumpkin_util::math::float_provider::FloatProvider> {
                Ok(match value {
                    Some(value) => serde_json::from_value(value.clone())
                        .map_err(|error| format!("proveedor de float: {error}"))?,
                    None => pumpkin_util::math::float_provider::FloatProvider::Constant(0.0),
                })
            };
            let velocity = |field: &str| -> Result<VelocitySource> {
                let source = value
                    .get(field)
                    .ok_or_else(|| format!("spawn_particles sin {field}"))?;
                Ok(VelocitySource {
                    movement_scale: source
                        .get("movement_scale")
                        .and_then(Value::as_f64)
                        .unwrap_or(0.0) as f32,
                    base: float(source.get("base"))?,
                })
            };
            Effect::SpawnParticles {
                particle: simple_particle(value.get("particle"))?
                    .ok_or("spawn_particles sin particle")?,
                horizontal_position: position("horizontal_position")?,
                vertical_position: position("vertical_position")?,
                horizontal_velocity: velocity("horizontal_velocity")?,
                vertical_velocity: velocity("vertical_velocity")?,
                speed: float(value.get("speed"))?,
            }
        }
        _ => return Err(format!("efecto de entidad {kind} fuera del contrato").into()),
    })
}

fn post_attack_effects(
    entries: Option<&Vec<Value>>,
) -> Result<
    &'static [pumpkin_data::enchantment::TargetedConditionalEffect<
        pumpkin_data::enchantment::EnchantmentEntityEffect,
    >],
> {
    use pumpkin_data::enchantment::{EnchantmentTarget, TargetedConditionalEffect};
    let Some(entries) = entries else {
        return Ok(&[]);
    };
    let target = |value: &Value| match value.as_str() {
        Some("attacker") => Ok(EnchantmentTarget::Attacker),
        Some("damaging_entity") => Ok(EnchantmentTarget::DamagingEntity),
        Some("victim") => Ok(EnchantmentTarget::Victim),
        _ => Err("objetivo de post_attack fuera del contrato"),
    };
    let effects = entries
        .iter()
        .map(|entry| {
            Ok(TargetedConditionalEffect {
                enchanted: Some(target(&entry["enchanted"])?),
                affected: Some(target(&entry["affected"])?),
                effect: entity_effect(&entry["effect"])?,
                requirements: None,
                dynamic_requirements: requirements(entry)?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(effects.leak())
}

/// Requirements of an effect entry, parsed with the loot condition parser.
fn requirements(
    entry: &Value,
) -> Result<Option<&'static pumpkin_util::loot_table::DynamicLootCondition>> {
    entry
        .get("requirements")
        .map(|requirements| {
            pumpkin_util::loot_table::parser::parse_condition(requirements)
                .map(leak)
                .ok_or_else(|| {
                    let mut shown = requirements.to_string();
                    shown.truncate(shown.floor_char_boundary(200));
                    format!("requisito de encantamiento fuera del contrato: {shown}").into()
                })
        })
        .transpose()
}

/// One vanilla `minecraft:attribute` location effect, the same fields as an attribute effect.
fn attribute_effect(entry: &Value) -> Result<EnchantmentAttributeEffect> {
    let attribute = entry["attribute"].as_str().unwrap_or_default();
    let attribute = pumpkin_data::attributes::Attributes::ALL
        .iter()
        .find(|known| known.name == attribute || known.name == format!("minecraft:{attribute}"))
        .ok_or_else(|| format!("atributo {attribute} desconocido"))?;
    let operation = match entry["operation"].as_str() {
        Some("add_value") => pumpkin_data::data_component_impl::Operation::AddValue,
        Some("add_multiplied_base") => {
            pumpkin_data::data_component_impl::Operation::AddMultipliedBase
        }
        Some("add_multiplied_total") => {
            pumpkin_data::data_component_impl::Operation::AddMultipliedTotal
        }
        other => return Err(format!("operación {other:?} fuera del contrato").into()),
    };
    Ok(EnchantmentAttributeEffect {
        id: leak_str(entry["id"].as_str().ok_or("atributo sin id")?),
        attribute,
        amount: level_based(&entry["amount"])?,
        operation,
    })
}

/// `location_changed`: attribute effects active while their requirements hold, and entity
/// effects that run on each block change while theirs hold.
#[allow(clippy::type_complexity)]
fn location_effects(
    entries: Option<&Vec<Value>>,
) -> Result<(
    &'static [ConditionalEffect<pumpkin_data::enchantment::EnchantmentEntityEffect>],
    &'static [ConditionalEffect<EnchantmentAttributeEffect>],
)> {
    let (mut entity, mut attributes) = (Vec::new(), Vec::new());
    let is_attribute = |effect: &Value| {
        bare(
            effect
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        ) == "attribute"
    };
    for entry in entries.into_iter().flatten() {
        let effect = &entry["effect"];
        let dynamic_requirements = requirements(entry)?;
        // Vanilla `all_of` runs each child, so attribute children become their own
        // attribute effects under the same requirements.
        let children = match effect.get("effects").and_then(Value::as_array) {
            Some(children) if bare(effect["type"].as_str().unwrap_or_default()) == "all_of" => {
                children.iter().collect()
            }
            _ => vec![effect],
        };
        let (attribute_children, others): (Vec<_>, Vec<_>) =
            children.into_iter().partition(|child| is_attribute(child));
        for child in attribute_children {
            attributes.push(ConditionalEffect {
                effect: attribute_effect(child)?,
                requirements: None,
                dynamic_requirements,
            });
        }
        let effect = match others.as_slice() {
            [] => continue,
            [single] if std::ptr::eq(*single, effect) => effect.clone(),
            _ => serde_json::json!({"type": "minecraft:all_of", "effects": others}),
        };
        entity.push(ConditionalEffect {
            effect: entity_effect(&effect)?,
            requirements: None,
            dynamic_requirements,
        });
    }
    Ok((entity.leak(), attributes.leak()))
}

/// Conditional entity effects (`tick`, `hit_block`, `projectile_spawned`) with their requirements.
fn tick_effects(
    entries: Option<&Vec<Value>>,
) -> Result<&'static [ConditionalEffect<pumpkin_data::enchantment::EnchantmentEntityEffect>]> {
    let effects = entries
        .into_iter()
        .flatten()
        .map(|entry| {
            Ok(ConditionalEffect {
                effect: entity_effect(&entry["effect"])?,
                requirements: None,
                dynamic_requirements: requirements(entry)?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(effects.leak())
}

/// `damage_immunity`: the effect is a unit, only the requirements decide.
fn immunity_effects(entries: Option<&Vec<Value>>) -> Result<&'static [ConditionalEffect<()>]> {
    let effects = entries
        .into_iter()
        .flatten()
        .map(|entry| {
            if entry["effect"]
                .as_object()
                .is_none_or(|effect| !effect.is_empty())
            {
                return Err("damage_immunity requiere un effect vacío".into());
            }
            Ok(ConditionalEffect {
                effect: (),
                requirements: None,
                dynamic_requirements: requirements(entry)?,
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
    let (location_changed, location_attributes) =
        location_effects(source.effect_list("minecraft:location_changed"))?;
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
            damage: value_effects(source.effect_list("minecraft:damage"))?,
            attributes: attribute_effects(source.effect_list("minecraft:attributes"))?,
            post_attack: post_attack_effects(source.effect_list("minecraft:post_attack"))?,
            location_changed,
            location_attributes,
            tick: tick_effects(source.effect_list("minecraft:tick"))?,
            hit_block: tick_effects(source.effect_list("minecraft:hit_block"))?,
            projectile_spawned: tick_effects(source.effect_list("minecraft:projectile_spawned"))?,
            projectile_count: value_effects(source.effect_list("minecraft:projectile_count"))?,
            damage_protection: value_effects(source.effect_list("minecraft:damage_protection"))?,
            item_damage: value_effects(source.effect_list("minecraft:item_damage"))?,
            projectile_spread: value_effects(source.effect_list("minecraft:projectile_spread"))?,
            projectile_piercing: value_effects(
                source.effect_list("minecraft:projectile_piercing"),
            )?,
            crossbow_charge_time: source
                .effects
                .get("minecraft:crossbow_charge_time")
                .map(value_effect)
                .transpose()?,
            prevent_equipment_drop: source.has_unit_effect("minecraft:prevent_equipment_drop"),
            prevent_armor_change: source.has_unit_effect("minecraft:prevent_armor_change"),
            damage_immunity: immunity_effects(source.effect_list("minecraft:damage_immunity"))?,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_attribute_children_of_all_of_location_effects() {
        let entries = vec![
            serde_json::json!({"effect": {"type": "minecraft:all_of", "effects": [
                {"type": "minecraft:attribute", "attribute": "minecraft:flying_speed", "id": "a:b",
                 "amount": 0.1, "operation": "add_value"},
                {"type": "minecraft:ignite", "duration": 4}
            ]}}),
        ];
        let (entity, attributes) = location_effects(Some(&entries)).unwrap();
        assert_eq!((entity.len(), attributes.len()), (1, 1));
        assert_eq!(attributes[0].effect.id, "a:b");
    }

    #[test]
    fn parses_the_dungeons_and_taverns_gravity_post_attack() {
        // `nova_structures:gravity` from Dungeons and Taverns 6.2.0.
        let entries: Vec<Value> = serde_json::from_str(
            r##"[{"affected":"victim","enchanted":"attacker",
            "effect":{"type":"all_of","effects":[
                {"type":"minecraft:explode","block_interaction":"none",
                 "immune_blocks":"#minecraft:blocks_wind_charge_explosions",
                 "knockback_multiplier":{"type":"minecraft:linear","base":-0.75,"per_level_above_first":-0.25},
                 "large_particle":{"type":"minecraft:portal"},"radius":6,
                 "small_particle":{"type":"minecraft:portal"},"sound":"minecraft:entity.enderman.teleport"},
                {"type":"minecraft:run_function","function":"nova_structures:enchantment/gravity_particles"}]},
            "requirements":{"type":"minecraft:entity_properties","entity":"direct_attacker",
                "predicate":{"entity_type":"#minecraft:arrows"}}}]"##,
        )
        .unwrap();
        let [effect] = post_attack_effects(Some(&entries)).unwrap() else {
            panic!("expected one effect");
        };
        assert!(effect.dynamic_requirements.is_some());
        let pumpkin_data::enchantment::EnchantmentEntityEffect::AllOf(inner) = &effect.effect
        else {
            panic!("expected all_of");
        };
        assert_eq!(inner.len(), 2);
        assert!(matches!(
            inner[0],
            pumpkin_data::enchantment::EnchantmentEntityEffect::Explode { sound: Some(_), .. }
        ));
        let tick: Vec<Value> = serde_json::from_str(
            r#"[{"affected":"victim","enchanted":"attacker","effect":{"type":"minecraft:replace_disk"}}]"#,
        )
        .unwrap();
        assert!(post_attack_effects(Some(&tick)).is_err());
    }

    /// Converts every enchantment of a JAR named by `DNT_JAR`; run with `--ignored`.
    #[test]
    #[ignore = "needs a local JAR"]
    fn converts_the_enchantments_of_a_local_jar() {
        let Ok(jar) = std::env::var("DNT_JAR") else {
            return;
        };
        let data = pumpkin_hybrid_compat::worldgen::fabric_worldgen(std::path::Path::new(&jar));
        let enchantments = match data {
            Ok(Some(data)) => data.enchantments,
            other => panic!("{:?}", other.err().map(|error| error.to_string())),
        };
        let ids: BTreeMap<String, u8> = enchantments
            .keys()
            .enumerate()
            .map(|(index, name)| (name.clone(), (Enchantment::ALL.len() + index) as u8))
            .collect();
        let mut failed = Vec::new();
        for (name, source) in &enchantments {
            if let Err(error) = definition(name, source, &ids) {
                failed.push(format!("{name}: {error}"));
            }
        }
        println!(
            "{} of {} convert",
            enchantments.len() - failed.len(),
            enchantments.len()
        );
        for failure in &failed {
            println!("FAIL {failure}");
        }
    }
}

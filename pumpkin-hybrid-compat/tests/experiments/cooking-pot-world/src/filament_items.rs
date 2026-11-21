//! Registers declarative Filament items before the Pumpkin item registry freezes.

use super::filament_blocks::item_name;
use pumpkin_core::data::datapack::dynamic_registry_loader::json_to_nbt_tag;
use pumpkin_data::{
    client_items::ClientItem,
    data_component::DataComponent,
    data_component_impl::{
        ConsumableImpl, ConsumeAnimation, ConsumeEffect, DataComponentImpl, FoodImpl, IdOr,
        LoreImpl, StatusEffectInstance, UseCooldownImpl, UseRemainderImpl,
    },
    effect::StatusEffect,
    item::Item,
    item_registry::ItemRegistration,
    sound::Sound,
};
use pumpkin_hybrid_compat::{
    Result,
    worldgen::{filament_blueprint::FilamentResourcePack, filament_item::FilamentItem},
};
use pumpkin_util::identifier::Identifier;
use serde::Deserialize;
use serde_json::Value;
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

type Components = Vec<(DataComponent, Box<dyn DataComponentImpl>)>;
type ItemJar = (PathBuf, BTreeMap<String, FilamentItem>);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Food {
    nutrition: i32,
    saturation: f32,
    #[serde(default)]
    can_always_eat: bool,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Consumable {
    consume_seconds: f32,
    animation: String,
    sound: String,
    has_consume_particles: bool,
    on_consume_effects: Vec<Effect>,
}

impl Default for Consumable {
    fn default() -> Self {
        Self {
            consume_seconds: 1.6,
            animation: "eat".into(),
            sound: "minecraft:entity.generic.eat".into(),
            has_consume_particles: true,
            on_consume_effects: Vec::new(),
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
enum Effect {
    #[serde(rename = "minecraft:apply_effects", alias = "apply_effects")]
    Apply {
        effects: Vec<EffectInstance>,
        #[serde(default = "certain")]
        probability: f32,
    },
    #[serde(rename = "minecraft:clear_all_effects", alias = "clear_all_effects")]
    Clear,
}

const fn certain() -> f32 {
    1.0
}
const fn visible() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EffectInstance {
    id: String,
    #[serde(default)]
    amplifier: u8,
    #[serde(default)]
    duration: i32,
    #[serde(default)]
    ambient: bool,
    #[serde(default = "visible")]
    show_particles: bool,
    show_icon: Option<bool>,
}

impl EffectInstance {
    fn compile(self) -> Result<StatusEffectInstance> {
        let effect =
            StatusEffect::from_name(self.id.strip_prefix("minecraft:").unwrap_or(&self.id))
                .ok_or_else(|| format!("efecto de consumo desconocido {}", self.id))?;
        Ok(StatusEffectInstance {
            effect_id: Cow::Borrowed(effect.minecraft_name),
            amplifier: i32::from(self.amplifier),
            duration: self.duration,
            ambient: self.ambient,
            show_particles: self.show_particles,
            show_icon: self.show_icon.unwrap_or(self.show_particles),
        })
    }
}

impl Consumable {
    fn compile(self) -> Result<ConsumableImpl> {
        if !self.consume_seconds.is_finite() || self.consume_seconds < 0.05 {
            return Err("duración de consumo inválida".into());
        }
        let animation = self
            .animation
            .parse::<ConsumeAnimation>()
            .map_err(|_| format!("animación de consumo desconocida {}", self.animation))?;
        let sound = Sound::from_name(self.sound.strip_prefix("minecraft:").unwrap_or(&self.sound))
            .ok_or_else(|| format!("sonido de consumo desconocido {}", self.sound))?;
        let effects = self
            .on_consume_effects
            .into_iter()
            .map(|effect| match effect {
                Effect::Apply {
                    effects,
                    probability,
                } => {
                    if !(0.0..=1.0).contains(&probability) {
                        return Err("probabilidad de consumo fuera de rango".into());
                    }
                    let effects = effects
                        .into_iter()
                        .map(EffectInstance::compile)
                        .collect::<Result<_>>()?;
                    Ok(ConsumeEffect::ApplyEffects((
                        Cow::Owned(effects),
                        probability,
                    )))
                }
                Effect::Clear => Ok(ConsumeEffect::ClearAllEffects),
            })
            .collect::<Result<_>>()?;
        Ok(ConsumableImpl::new(
            self.consume_seconds,
            animation,
            IdOr::Id(sound),
            self.has_consume_particles,
            Cow::Owned(effects),
        ))
    }
}

fn component(name: &str, value: Value) -> Result<(DataComponent, Box<dyn DataComponentImpl>)> {
    let component = match name.strip_prefix("minecraft:").unwrap_or(name) {
        "food" => {
            let food: Food = serde_json::from_value(value)?;
            if u8::try_from(food.nutrition).is_err()
                || !food.saturation.is_finite()
                || food.saturation < 0.0
            {
                return Err("nutrición o saturación fuera de rango".into());
            }
            (
                DataComponent::Food,
                FoodImpl {
                    nutrition: food.nutrition,
                    saturation: food.saturation,
                    can_always_eat: food.can_always_eat,
                }
                .to_dyn(),
            )
        }
        "consumable" => (
            DataComponent::Consumable,
            serde_json::from_value::<Consumable>(value)?
                .compile()?
                .to_dyn(),
        ),
        "lore" => (
            DataComponent::Lore,
            LoreImpl {
                lines: serde_json::from_value(value)?,
            }
            .to_dyn(),
        ),
        "use_cooldown" => {
            let mut cooldown: UseCooldownImpl = serde_json::from_value(value)?;
            if !cooldown.seconds.is_finite() || cooldown.seconds <= 0.0 {
                return Err("duración de enfriamiento inválida".into());
            }
            if let Some(group) = &mut cooldown.cooldown_group {
                *group = Identifier::parse(group)?.to_string();
            }
            (DataComponent::UseCooldown, cooldown.to_dyn())
        }
        "use_remainder" => (
            DataComponent::UseRemainder,
            UseRemainderImpl::read_data(&json_to_nbt_tag(&value))
                .ok_or("resto de consumo inválido o no registrado")?
                .to_dyn(),
        ),
        _ => {
            return Err(format!("componente de ítem de Filament fuera del contrato {name}").into());
        }
    };
    Ok(component)
}

fn prepare(
    item: FilamentItem,
    source: &std::path::Path,
    pack: &mut FilamentResourcePack,
) -> Result<(ItemRegistration, ClientItem)> {
    if let Some(name) = item.behaviour.keys().next() {
        return Err(format!("comportamiento de ítem de Filament fuera del contrato {name}").into());
    }
    let properties = item.properties;
    if properties.durability.is_some()
        || properties.fire_resistant
        || properties.copy_tags
        || !properties.lore.is_empty()
        || item.display_name.is_some()
        || item.group.is_some()
        || !item.item_tags.is_empty()
        || !item.translations.is_empty()
    {
        return Err("propiedades adicionales del ítem fuera del contrato".into());
    }
    let base = match item.vanilla_item.as_deref() {
        None => &Item::PAPER,
        Some(id) => Item::from_registry_key(id.strip_prefix("minecraft:").unwrap_or(id))
            .filter(|base| !base.is_dynamic() && *base != &Item::AIR)
            .ok_or_else(|| format!("ítem vanilla desconocido {id}"))?,
    };
    if base != &Item::PAPER && !properties.copy_components {
        return Err("base vanilla distinta de papel sin copy_components fuera del contrato".into());
    }
    let mut components: Components = if properties.copy_components {
        base.components
            .iter()
            .map(|(id, data)| (*id, data.clone_dyn()))
            .collect()
    } else {
        Vec::new()
    };
    let mut declared = Vec::new();
    for (name, value) in item.components {
        let (id, value) = component(&name, value).map_err(|error| format!("{name}: {error}"))?;
        if declared.contains(&id) {
            return Err(format!("componente de ítem duplicado {name}").into());
        }
        declared.push(id);
        components.retain(|(other, _)| *other != id);
        components.push((id, value));
    }
    let model = if let Some(resource) = item.item_resource {
        if resource.models.len() != 1
            || resource.parent.is_some()
            || !resource.textures.is_empty()
            || item.item_model.is_some()
        {
            return Err("variantes o generación del recurso de ítem fuera del contrato".into());
        }
        let model = resource
            .models
            .get("default")
            .ok_or("modelo default ausente")?;
        pack.add_declared_item(&item.id, model, source)?;
        item.id.clone()
    } else {
        match item.item_model {
            Some(model) if !model.contains(':') || model.starts_with("minecraft:") => {
                Identifier::parse(&model)?.to_string()
            }
            Some(model) => {
                return Err(
                    format!("selector de ítem personalizado fuera del contrato {model}").into(),
                );
            }
            None => base.resource_location().into_owned(),
        }
    };
    let client = ClientItem {
        item: base,
        model,
        name: item_name(&item.id),
    };
    let registration = ItemRegistration {
        key: item.id,
        components,
        max_stack_size: Some(properties.stack_size),
    };
    Ok((registration, client))
}

pub(super) fn register(
    jars: Vec<ItemJar>,
    pack: &mut FilamentResourcePack,
) -> Result<Vec<(u16, ClientItem)>> {
    let mut definitions = BTreeMap::new();
    for (jar, items) in jars {
        let namespaces: BTreeSet<_> = items
            .keys()
            .filter_map(|id| id.split_once(':').map(|(namespace, _)| namespace))
            .collect();
        for namespace in namespaces {
            pack.add_item_languages(namespace, &jar)
                .map_err(|error| format!("{}: {error}", jar.display()))?;
        }
        for (id, item) in items {
            if definitions
                .insert(id.clone(), (jar.clone(), item))
                .is_some()
            {
                return Err(format!("{}: ítem de Filament duplicado {id}", jar.display()).into());
            }
        }
    }
    let items = definitions
        .into_iter()
        .map(|(id, (jar, item))| {
            prepare(item, &jar, pack)
                .map_err(|error| format!("{}: ítem {id}: {error}", jar.display()).into())
        })
        .collect::<Result<Vec<_>>>()?;
    items
        .into_iter()
        .map(|(registration, client)| {
            let item = Item::register_dynamic(registration)?;
            Ok((item.id, client))
        })
        .collect()
}

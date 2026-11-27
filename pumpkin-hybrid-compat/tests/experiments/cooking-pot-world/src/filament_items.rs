//! Registers declarative Filament items before the Pumpkin item registry freezes.

use super::filament_blocks::item_name;
use pumpkin_core::command::CommandSender;
use pumpkin_core::data::datapack::dynamic_registry_loader::json_to_nbt_tag;
use pumpkin_core::entity::{
    Entity, EntityBase, player::Player, projectile::snowball::SnowballEntity,
};
use pumpkin_core::item::{ItemBehaviour, items::install_dynamic_item_behaviours};
use pumpkin_data::{
    client_items::ClientItem,
    data_component::DataComponent,
    data_component_impl::{
        ConsumableImpl, ConsumeAnimation, ConsumeEffect, DamageImpl, DataComponentImpl, FoodImpl,
        IdOr, LoreImpl, MaxDamageImpl, StatusEffectInstance, UseCooldownImpl, UseRemainderImpl,
    },
    effect::StatusEffect,
    item::Item,
    item_registry::ItemRegistration,
    sound::Sound,
};
use pumpkin_data::{entity::EntityType, sound::SoundCategory, statistic::StatisticCategory};
use pumpkin_hybrid_compat::{
    Result,
    worldgen::{filament_blueprint::FilamentResourcePack, filament_item::FilamentItem},
};
use pumpkin_util::Hand;
use pumpkin_util::identifier::Identifier;
use pumpkin_util::math::{vector2::Vector2, vector3::Vector3};
use serde::Deserialize;
use serde_json::Value;
use std::sync::Arc;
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

/// Filament `filament:item_interact_execute` (`Execute`): runs commands when the item is used.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExecuteConfig {
    #[serde(default)]
    consumes: bool,
    command: Option<String>,
    commands: Option<Vec<String>>,
    #[serde(default)]
    console: bool,
    sound: Option<String>,
    /// Filament `ExecuteInteractItem.Config.damages`: `hurtAndBreak(1)` when not consuming.
    #[serde(default)]
    damages: bool,
}

/// Filament `filament:snowball`: throws the item as a snowball and runs commands where it hits.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SnowballConfig {
    #[serde(default = "inaccuracy")]
    inaccuracy: f32,
    #[serde(default = "power")]
    power: f32,
    #[serde(default)]
    dispenser_support: bool,
    hit_command: Option<String>,
    hit_commands: Option<Vec<String>>,
    entity_hit_command: Option<String>,
    entity_hit_commands: Option<Vec<String>>,
    #[serde(default = "at_hit")]
    execute_at_hit: bool,
}

const fn inaccuracy() -> f32 {
    1.0
}

const fn power() -> f32 {
    1.5
}

const fn at_hit() -> bool {
    true
}

fn command_list(list: Option<Vec<String>>, one: Option<String>) -> Option<Vec<String>> {
    list.or_else(|| one.map(|command| vec![command]))
}

enum FilamentUse {
    Execute {
        commands: Vec<String>,
        consumes: bool,
        damages: bool,
        console: bool,
        sound: Option<Sound>,
    },
    Snowball {
        power: f32,
        inaccuracy: f32,
        hit: Option<Vec<String>>,
        entity_hit: Option<Vec<String>>,
        at_hit: bool,
    },
}

/// Filament `ExecuteUtil`: the server source with the player as entity and position, every
/// permission and no output; `console` also takes the player's rotation.
fn run_as_player(
    player: &Arc<Player>,
    at: Option<Vector3<f64>>,
    console: bool,
    commands: &[String],
) {
    let world = player.world();
    let Some(server) = world.server.upgrade() else {
        return;
    };
    let mut source = CommandSender::Console
        .into_source(&server)
        .with_world(world.clone())
        .with_entity(player.clone())
        .with_position(at.unwrap_or_else(|| player.position()))
        .with_silent();
    if console {
        let (yaw, pitch) = player.rotation();
        source = source.with_rotation(Vector2::new(pitch, yaw));
    }
    let name = &player.gameprofile.name;
    for command in commands {
        let command = if console {
            command.clone()
        } else {
            command.replace("${player}", name).replace("%player%", name)
        };
        server.run_command(source.clone(), command);
    }
}

impl ItemBehaviour for FilamentUse {
    fn normal_use_with_hand(&self, item: &Item, player: &Player, yaw: f32, pitch: f32, hand: Hand) {
        let mut stack = match hand {
            Hand::Right => player.inventory.held_item(),
            Hand::Left => player.inventory.off_hand_item(),
        };
        if stack.is_empty() || stack.item.id != item.id {
            return;
        }
        let Some(player_arc) = player.world().get_player_by_uuid(player.gameprofile.id) else {
            return;
        };
        let world = player.world();
        match self {
            Self::Execute {
                commands,
                consumes,
                damages,
                console,
                sound,
            } => {
                run_as_player(&player_arc, None, *console, commands);
                player.increment_stat(StatisticCategory::Used, i32::from(item.id), 1);
                if let Some(sound) = sound {
                    world.play_sound_fine(
                        *sound,
                        SoundCategory::Neutral,
                        &player.position(),
                        1.0,
                        1.0,
                    );
                }
                if !*consumes && !*damages {
                    return;
                }
                // Filament acts on the item in hand after its commands, which may have changed it.
                stack = match hand {
                    Hand::Right => player.inventory.held_item(),
                    Hand::Left => player.inventory.off_hand_item(),
                };
                if stack.is_empty() {
                    return;
                }
                if *consumes {
                    // Filament shrinks the stack even in creative mode.
                    stack.decrement(1);
                } else {
                    player.damage_held_stack(&mut stack, 1, hand);
                }
            }
            Self::Snowball {
                power,
                inaccuracy,
                hit,
                entity_hit,
                at_hit,
            } => {
                let position = player.position();
                world.play_sound_fine(
                    Sound::EntitySnowballThrow,
                    SoundCategory::Neutral,
                    &position,
                    0.5,
                    0.4 / (rand::random::<f32>() * 0.4 + 0.8),
                );
                let entity = Entity::new(world.clone(), position, &EntityType::SNOWBALL);
                let mut snowball = SnowballEntity::new_shot(entity, player.get_entity());
                snowball
                    .thrown
                    .set_velocity_from(pitch, yaw, 0.0, *power, *inaccuracy);
                let (hit, entity_hit, at_hit) = (hit.clone(), entity_hit.clone(), *at_hit);
                snowball.on_hit_hook = Some(Arc::new(move |owner, pos, target| {
                    let Some(owner) = owner.filter(|owner| owner.get_player().is_some()) else {
                        return;
                    };
                    let Some(player) = owner
                        .get_entity()
                        .world
                        .load()
                        .get_player_by_uuid(owner.get_entity().entity_uuid)
                    else {
                        return;
                    };
                    let commands = match target {
                        Some(target) => entity_hit.clone().or_else(|| hit.clone()).map(|list| {
                            let uuid = target.get_entity().entity_uuid.to_string();
                            list.iter()
                                .map(|command| command.replace("%target%", &uuid))
                                .collect()
                        }),
                        None => hit.clone(),
                    };
                    if let Some(commands) = commands {
                        run_as_player(&player, at_hit.then_some(pos), false, &commands);
                    }
                }));
                world.spawn_entity(Arc::new(snowball));
                stack.decrement_unless_creative(player.gamemode.load(), 1);
                player.increment_stat(StatisticCategory::Used, i32::from(item.id), 1);
            }
        }
        match hand {
            Hand::Right => player.inventory.set_held_item(stack),
            Hand::Left => player.inventory.set_stack_in_hand(Hand::Left, stack),
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

fn behaviour(name: &str, value: Value) -> Result<FilamentUse> {
    Ok(match name.strip_prefix("filament:").unwrap_or(name) {
        "item_interact_execute" | "execute" => {
            let config: ExecuteConfig = serde_json::from_value(value)?;
            FilamentUse::Execute {
                commands: command_list(config.commands, config.command)
                    .ok_or("item_interact_execute sin comandos fuera del contrato")?,
                consumes: config.consumes,
                damages: config.damages,
                console: config.console,
                sound: config
                    .sound
                    .map(|sound| {
                        Sound::from_name(sound.strip_prefix("minecraft:").unwrap_or(&sound))
                            .ok_or_else(|| format!("sonido desconocido {sound}"))
                    })
                    .transpose()?,
            }
        }
        "snowball" => {
            let config: SnowballConfig = serde_json::from_value(value)?;
            if config.dispenser_support
                || !config.power.is_finite()
                || !config.inaccuracy.is_finite()
            {
                return Err("snowball: dispensador o valores fuera del contrato".into());
            }
            FilamentUse::Snowball {
                power: config.power,
                inaccuracy: config.inaccuracy,
                hit: command_list(config.hit_commands, config.hit_command),
                entity_hit: command_list(config.entity_hit_commands, config.entity_hit_command),
                at_hit: config.execute_at_hit,
            }
        }
        _ => {
            return Err(
                format!("comportamiento de ítem de Filament fuera del contrato {name}").into(),
            );
        }
    })
}

fn prepare(
    item: FilamentItem,
    source: &std::path::Path,
    pack: &mut FilamentResourcePack,
) -> Result<(ItemRegistration, ClientItem, Option<FilamentUse>)> {
    let mut behaviours = item
        .behaviour
        .into_iter()
        .map(|(name, value)| behaviour(&name, value).map_err(|error| format!("{name}: {error}")))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if behaviours.len() > 1 {
        return Err("varios comportamientos de uso en un ítem fuera del contrato".into());
    }
    let behaviour = behaviours.pop();
    let properties = item.properties;
    if properties.fire_resistant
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
    // Filament's `durability` is vanilla `Item.Properties.durability`: max damage, no damage.
    if let Some(durability) = properties.durability {
        components
            .retain(|(id, _)| !matches!(id, DataComponent::MaxDamage | DataComponent::Damage));
        components.push((
            DataComponent::MaxDamage,
            MaxDamageImpl {
                max_damage: durability,
            }
            .to_dyn(),
        ));
        components.push((DataComponent::Damage, DamageImpl { damage: 0 }.to_dyn()));
    }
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
        max_stack_size: Some(if properties.durability.is_some() {
            1
        } else {
            properties.stack_size
        }),
    };
    Ok((registration, client, behaviour))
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
    let mut behaviours: Vec<(u16, Arc<dyn ItemBehaviour>)> = Vec::new();
    let registered = items
        .into_iter()
        .map(|(registration, client, behaviour)| {
            let item = Item::register_dynamic(registration)?;
            if let Some(behaviour) = behaviour {
                behaviours.push((item.id, Arc::new(behaviour)));
            }
            Ok((item.id, client))
        })
        .collect::<Result<Vec<_>>>()?;
    // The items of code mods have their compiled behaviour.
    behaviours.extend(crate::server_mixins::item_behaviours());
    if !behaviours.is_empty() {
        install_dynamic_item_behaviours(behaviours)?;
    }
    Ok(registered)
}

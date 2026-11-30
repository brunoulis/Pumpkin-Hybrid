//! The server's hooks for mixins on items, item entities, players, neighbor updates and chunk
//! data (see the patch `fabric-forgeendertech-hooks`): each runs the mod's handler where vanilla
//! runs its target, with the server's objects the handler reads.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use pumpkin_core::entity::EntityBase;
use pumpkin_core::entity::player::Player;
use pumpkin_core::world::World;
use pumpkin_data::data_component::DataComponent;
use pumpkin_data::data_component_impl::MaxDamageImpl;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_hybrid_compat::aot::general::ServerInjection;
use pumpkin_hybrid_compat::aot::general_runtime::{
    GeneralModule, read_integer, read_string, string,
};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::tag::NbtTag;
use pumpkin_util::math::vector2::Vector2;

use super::{Object, SERVER, add, argument, position, run, warn};

const UTIL: &str = "net/minecraft/util/Util";
const ITEM_ENTITY: &str = "net/minecraft/world/entity/item/ItemEntity";
const SERVER_PLAYER: &str = "net/minecraft/server/level/ServerPlayer";
const ITEM_STACK: &str = "net/minecraft/world/item/ItemStack";
const NEIGHBOR_UPDATER: &str = "net/minecraft/world/level/redstone/CollectingNeighborUpdater";
const CHUNK_DATA: &str = "net/minecraft/world/level/chunk/storage/SerializableChunkData";
const CHUNK_MAP: &str = "net/minecraft/server/level/ChunkMap";
const BRUSH: &str = "net/minecraft/world/item/BrushItem";

/// `Util.shutdownExecutors`, which runs once the server stopped.
static SHUTDOWN: OnceLock<ServerInjection> = OnceLock::new();

fn callback() -> i64 {
    add(Object::Callback(Rc::new(Cell::new(false))))
}

fn returnable(value: i64) -> (i64, Rc<RefCell<(bool, i64)>>) {
    let state = Rc::new(RefCell::new((false, value)));
    (add(Object::Returnable(state.clone())), state)
}

fn stack(stack: &ItemStack) -> i64 {
    add(Object::Stack(Rc::new(RefCell::new(stack.clone()))))
}

/// The server's own `Arc` of a player, which the mod's objects keep.
fn player(player: &Player) -> i64 {
    player
        .world()
        .get_player_by_uuid(player.gameprofile.id)
        .map_or(0, |player| add(Object::Player(player)))
}

/// The level of a dimension, by its folder.
fn level(dimension: &Path) -> Option<Arc<World>> {
    let server = SERVER.get().and_then(std::sync::Weak::upgrade)?;
    server
        .worlds
        .load()
        .iter()
        .find(|world| world.level.level_folder.dim_folder == dimension)
        .cloned()
}

/// Runs a hook's handler in a scope of its own; a failure is logged with the hook's name.
fn hooked(
    module: &GeneralModule,
    injection: &ServerInjection,
    words: impl FnOnce() -> Vec<i64>,
) -> Option<i64> {
    let ran = super::together(|| run(module, injection, &words()));
    if ran.is_none() {
        warn(&format!(
            "{}.{}: el manejador {}.{} falló",
            injection.target.rsplit('/').next().unwrap_or_default(),
            injection.method,
            injection.mixin,
            injection.handler
        ));
    }
    ran
}

/// Installs the hooks the installed mods' injections need, once their initializers ran.
pub(super) fn install(
    module: &Arc<GeneralModule>,
    find: &dyn Fn(&str, &str) -> Option<ServerInjection>,
) -> pumpkin_hybrid_compat::Result<()> {
    if let Some(injection) = find(UTIL, "shutdownExecutors") {
        SHUTDOWN.set(injection).ok();
    }
    if let Some(injection) = find(ITEM_ENTITY, "tick") {
        let module = module.clone();
        pumpkin_core::world::ITEM_ENTITY_TICK_HOOK
            .set(Box::new(move |entity| {
                let entity: *const _ = entity;
                hooked(&module, &injection, || {
                    vec![add(Object::ItemEntity(entity)), callback()]
                });
            }))
            .map_err(|_| "ya hay un gancho de ItemEntity.tick")?;
    }
    if let Some(injection) = find(SERVER_PLAYER, "drop") {
        let module = module.clone();
        pumpkin_core::world::PLAYER_DROP_HOOK
            .set(Box::new(move |who, entity| {
                let entity: *const _ = &**entity;
                hooked(&module, &injection, || {
                    let item = entity_stack(entity);
                    vec![
                        player(who),
                        add(Object::Stack(Rc::new(RefCell::new(item)))),
                        0,
                        add(Object::Inert),
                        returnable(add(Object::ItemEntity(entity))).0,
                    ]
                });
            }))
            .map_err(|_| "ya hay un gancho de ServerPlayer.drop")?;
    }
    if let Some(injection) = find(ITEM_STACK, "finishUsingItem") {
        let module = module.clone();
        pumpkin_core::world::FINISH_USING_ITEM_HOOK
            .set(Box::new(move |world, item, entity: &dyn EntityBase| {
                hooked(&module, &injection, || {
                    // shortcut: only a player is a `LivingEntity` the mod's objects can hold;
                    // upgrade when a mod reads another entity that finishes using an item.
                    let living = entity
                        .get_player()
                        .map_or_else(|| add(Object::Inert), player);
                    vec![
                        stack(item),
                        add(Object::World(world.clone())),
                        living,
                        returnable(0).0,
                    ]
                });
            }))
            .map_err(|_| "ya hay un gancho de ItemStack.finishUsingItem")?;
    }
    if let Some(injection) = find(ITEM_STACK, "inventoryTick") {
        let module = module.clone();
        pumpkin_core::world::INVENTORY_TICK_HOOK
            .set(Box::new(move |who, item, equipped| {
                hooked(&module, &injection, || {
                    // shortcut: the stack is a copy, so what the handler changes in it is lost;
                    // upgrade when a mod changes a ticked stack on the server.
                    vec![
                        stack(item),
                        add(Object::World(who.world())),
                        player(who),
                        if equipped { add(Object::Inert) } else { 0 },
                        callback(),
                    ]
                });
            }))
            .map_err(|_| "ya hay un gancho de ItemStack.inventoryTick")?;
    }
    if let Some(injection) = find(ITEM_STACK, "isValidRepairItem") {
        let module = module.clone();
        pumpkin_data::item_stack::VALID_REPAIR_ITEM_HOOK
            .set(Box::new(move |item, repair| {
                let mut answer = None;
                hooked(&module, &injection, || {
                    let (word, state) = returnable(0);
                    answer = Some(state);
                    vec![stack(item), stack(repair), word]
                })?;
                let (cancelled, value) = *answer?.borrow();
                cancelled.then(|| {
                    pumpkin_hybrid_compat::aot::general_runtime::boolean(true) == Some(value)
                })
            }))
            .map_err(|_| "ya hay un gancho de ItemStack.isValidRepairItem")?;
    }
    if let Some(injection) = find(ITEM_STACK, "<init>") {
        created_stacks(module, &injection)?;
    }
    if let Some(injection) = find(NEIGHBOR_UPDATER, "updateNeighborsAtExceptFromFacing") {
        let module = module.clone();
        pumpkin_core::world::NEIGHBORS_UPDATE_HOOK
            .set(Box::new(move |world, pos, block, except| {
                hooked(&module, &injection, || {
                    vec![
                        add(Object::Updater(world.clone())),
                        add(Object::Pos(pos.0.x, pos.0.y, pos.0.z)),
                        add(Object::Block(pumpkin_data::Block::from_id(block.id))),
                        except.map_or(0, |side| add(Object::Direction(side))),
                        // The orientation: experimental redstone, which the server has off.
                        0,
                        callback(),
                    ]
                });
            }))
            .map_err(|_| "ya hay un gancho de actualizaciones de vecinos")?;
    }
    if let Some(injection) = find(BRUSH, "onUseTick") {
        let module = module.clone();
        pumpkin_core::world::BRUSH_TARGET_HOOK
            .set(Box::new(move |who, item, pos| {
                let target = hooked(&module, &injection, || {
                    vec![
                        add(Object::Inert),
                        add(Object::Hit(pos.0.x, pos.0.y, pos.0.z)),
                        add(Object::World(who.world())),
                        player(who),
                        stack(item),
                        i64::from(pumpkin_core::item::ItemBehaviour::get_use_duration(
                            &pumpkin_core::item::items::brush::BrushItem,
                        )),
                    ]
                });
                target
                    .and_then(|word| position(argument(word)))
                    .unwrap_or(pos)
            }))
            .map_err(|_| "ya hay un gancho del pincel")?;
    }
    if let Some(injection) = find(CHUNK_DATA, "parse") {
        let module = module.clone();
        pumpkin_world::generation::code_hooks::CHUNK_DATA_LOADED
            .set(Box::new(move |dimension, pos, structures| {
                // shortcut: a chunk read before the server runs (its spawn area) has no level
                // for the handler yet; upgrade when the levels are known before they load.
                let Some(world) = level(dimension) else {
                    return;
                };
                hooked(&module, &injection, || {
                    let mut root = NbtCompound::new();
                    // shortcut: the handler checks only that the tag has a status.
                    root.put_string("Status", "minecraft:full".to_owned());
                    root.put_int("xPos", pos.x);
                    root.put_int("zPos", pos.y);
                    root.put_compound("structures", structures.clone());
                    vec![
                        add(Object::World(world)),
                        add(Object::Inert),
                        add(Object::Compound(Rc::new(RefCell::new(root)))),
                        returnable(0).0,
                    ]
                });
            }))
            .map_err(|_| "ya hay un gancho de lectura de chunks")?;
    }
    if let Some(injection) = find(CHUNK_MAP, "save") {
        let module = module.clone();
        pumpkin_world::generation::code_hooks::CHUNK_DATA_SAVING
            .set(Box::new(move |dimension, pos: Vector2<i32>| {
                let Some(world) = level(dimension) else {
                    return NbtCompound::new();
                };
                let data = hooked(&module, &injection, || {
                    vec![
                        add(Object::Inert),
                        add(Object::World(world.clone())),
                        add(Object::Chunk(world.clone(), pos.x, pos.y)),
                    ]
                });
                match data.and_then(argument) {
                    Some(Object::ChunkSave(structures)) => structures.take(),
                    _ => NbtCompound::new(),
                }
            }))
            .map_err(|_| "ya hay un gancho de guardado de chunks")?;
    }
    Ok(())
}

/// Runs `Util.shutdownExecutors`'s handler, as the server has stopped.
pub(super) fn shutdown(module: &GeneralModule) {
    if let Some(injection) = SHUTDOWN.get() {
        hooked(module, injection, || vec![callback()]);
    }
}

/// The components the handlers of `ItemStack`'s constructor set for each item, which depend on
/// the item alone until a restart: the hook sets them in each new stack without the module.
fn created_stacks(
    module: &GeneralModule,
    injection: &ServerInjection,
) -> pumpkin_hybrid_compat::Result<()> {
    let mut max_damage = Vec::new();
    let mut any = false;
    for item in (0..=u16::MAX).map_while(Item::from_id) {
        let sets = Rc::new(RefCell::new(Vec::new()));
        hooked(module, injection, || {
            vec![
                add(Object::Inert),
                add(Object::ItemHolder(super::items::item_object(item))),
                1,
                add(Object::ComponentPatch(sets.clone())),
                callback(),
            ]
        })
        .ok_or("ItemStack.<init>: el manejador falló")?;
        let mut damage = None;
        for (slot, value) in sets.take() {
            match slot {
                DataComponent::MaxDamage => {
                    damage = Some(read_integer(value).ok_or("MAX_DAMAGE sin entero")?)
                }
                other => {
                    return Err(format!(
                        "ItemStack.<init>: el mod pone {other:?}, fuera del contrato"
                    )
                    .into());
                }
            }
        }
        any |= damage.is_some();
        max_damage.push(damage);
    }
    println!(
        "Mixins del servidor: ItemStack.<init> cambia {} objetos",
        max_damage.iter().flatten().count()
    );
    if any {
        let max_damage = max_damage.into_boxed_slice();
        pumpkin_data::item_stack::STACK_CREATED_HOOK
            .set(Box::new(move |stack| {
                if let Some(Some(damage)) = max_damage.get(usize::from(stack.item.id)) {
                    stack.set_data_component(MaxDamageImpl {
                        max_damage: *damage,
                    });
                }
            }))
            .map_err(|_| "ya hay un gancho de ItemStack.<init>")?;
    }
    Ok(())
}

/// A copy of an item entity's stack.
fn entity_stack(entity: *const pumpkin_core::entity::item::ItemEntity) -> ItemStack {
    // SAFETY: the entity is lent for the hook's call; its object goes with the call's scope.
    unsafe { &*entity }.item_stack()
}

fn compound<R>(object: &Object, f: impl FnOnce(&mut NbtCompound) -> R) -> Option<R> {
    match object {
        Object::Compound(tag) | Object::ChunkSave(tag) => Some(f(&mut tag.borrow_mut())),
        _ => None,
    }
}

/// The calls on the objects of these hooks.
pub(super) fn serve(
    class: &str,
    name: &str,
    this: Option<Object>,
    arguments: &[i64],
) -> Option<Option<i64>> {
    let key = || read_string(arguments[0]);
    let answer = match (class, name) {
        // By the receiver: a mixin's `@Shadow` names the mixin's class.
        (_, "getItem") if matches!(this, Some(Object::ItemEntity(_))) => match this? {
            Object::ItemEntity(entity) => {
                add(Object::Stack(Rc::new(RefCell::new(entity_stack(entity)))))
            }
            _ => return None,
        },
        ("ItemEntity", "instanceof") => matches!(this, Some(Object::ItemEntity(_))).into(),
        ("BlockHitResult", "getBlockPos") => match this? {
            Object::Hit(x, y, z) => add(Object::Pos(x, y, z)),
            _ => return None,
        },
        (_, "get.level") if matches!(this, Some(Object::Updater(_))) => match this? {
            Object::Updater(world) => add(Object::World(world)),
            _ => return None,
        },
        ("Holder", "isBound") if matches!(this, Some(Object::ItemHolder(_))) => 1,
        ("Holder", "value") => match this? {
            Object::ItemHolder(item) => item,
            _ => return None,
        },
        ("PatchedDataComponentMap", "set") => match this? {
            Object::ComponentPatch(sets) => {
                let Object::VanillaComponent(slot) = argument(arguments[0])? else {
                    return None;
                };
                sets.borrow_mut().push((slot, arguments[1]));
                // The previous value: a new stack's patch has none.
                0
            }
            _ => return None,
        },
        ("DataComponents", static_name) if static_name.starts_with("static.") => {
            let slot =
                DataComponent::try_from_name(&static_name["static.".len()..].to_ascii_lowercase())?;
            super::constant(
                Object::VanillaComponent(slot),
                |known| matches!(known, Object::VanillaComponent(other) if *other == slot),
            )
        }
        // `SerializableChunkData.copyOf`, as `ChunkMap.save`'s redirect calls it: its structure
        // data is what code mods add, saved with the chunk's custom data.
        ("SerializableChunkData", "copyOf") => {
            add(Object::ChunkSave(Rc::new(RefCell::new(NbtCompound::new()))))
        }
        ("SerializableChunkData", "structureData") => match this? {
            Object::ChunkSave(tag) => add(Object::Compound(tag)),
            _ => return None,
        },
        ("CompoundTag", "<init>") => {
            add(Object::Compound(Rc::new(RefCell::new(NbtCompound::new()))))
        }
        ("CompoundTag", "instanceof") => matches!(this, Some(Object::Compound(_))).into(),
        ("CompoundTag", "contains") => {
            let key = key()?;
            compound(&this?, |tag| tag.child_tags.contains_key(key.as_str()))?.into()
        }
        ("CompoundTag", "getIntOr") => {
            compound(&this?, |tag| match tag.child_tags.get(key()?.as_str()) {
                Some(NbtTag::Int(value)) => Some(i64::from(*value)),
                _ => Some(arguments[1]),
            })??
        }
        ("CompoundTag", "getCompoundOrEmpty") => {
            let child =
                compound(&this?, |tag| tag.get_compound(&key()?).cloned())?.unwrap_or_default();
            add(Object::Compound(Rc::new(RefCell::new(child))))
        }
        ("CompoundTag", "put") => {
            let value = match argument(arguments[1])? {
                Object::Compound(child) => NbtTag::Compound(child.borrow().clone()),
                _ => return None,
            };
            let key = key()?;
            compound(&this?, |tag| tag.child_tags.insert(key.into(), value))?;
            0
        }
        ("CompoundTag", "putString") => {
            let (key, value) = (key()?, read_string(arguments[1])?);
            compound(&this?, |tag| tag.put_string(&key, value))?;
            0
        }
        ("CompoundTag", "getStringOr") => {
            compound(&this?, |tag| match tag.child_tags.get(key()?.as_str()) {
                Some(NbtTag::String(value)) => Some(string(value.as_ref())),
                _ => Some(arguments[1]),
            })??
        }
        ("CompoundTag", "isEmpty") => compound(&this?, |tag| tag.is_empty())?.into(),
        _ => return None,
    };
    Some(Some(answer))
}

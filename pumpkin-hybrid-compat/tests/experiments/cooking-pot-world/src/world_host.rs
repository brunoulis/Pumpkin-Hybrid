//! Minecraft's world types for the general modules of Fabric block classes: each slot the
//! module calls runs on Pumpkin's objects with vanilla's semantics. Objects are handles into
//! the scope of the one call the server makes, which ends with it.

use pumpkin_core::{
    block::{BlockBehaviour, OnLandedUponArgs},
    entity::EntityBase,
    world::World,
};
use pumpkin_data::Block;
use pumpkin_hybrid_compat::{
    Result,
    aot::general_runtime::{GeneralModule, HostSlot, wrap},
};
use pumpkin_util::math::vector3::Vector3;
use std::{cell::RefCell, sync::Arc};

const FALL_ON: &str = "(Lnet/minecraft/world/level/Level;Lnet/minecraft/world/level/block/state/BlockState;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/entity/Entity;D)V";

/// A server object of the current call.
#[derive(Clone)]
enum Object {
    World(Arc<World>),
    /// Valid while the call that made the scope runs.
    Entity(*const (dyn EntityBase + 'static)),
    Block(&'static Block),
    BlockState(u16),
    BlockPos(i32, i32, i32),
    Vec3(Vector3<f64>),
    DamageSources,
    FallDamage,
    ChunkSource,
    /// `ClientboundSetEntityMotionPacket`: the entity's motion when made.
    Motion(Vector3<f64>),
    Connection(*const (dyn EntityBase + 'static)),
}

thread_local! {
    static SCOPE: RefCell<Vec<Object>> = const { RefCell::new(Vec::new()) };
}

fn add(object: Object) -> i64 {
    SCOPE.with(|scope| {
        let mut scope = scope.borrow_mut();
        scope.push(object);
        wrap(scope.len() as u64)
    })
}

fn get(handle: Option<u64>) -> Option<Object> {
    let index = usize::try_from(handle?).ok()?.checked_sub(1)?;
    SCOPE.with(|scope| scope.borrow().get(index).cloned())
}

fn argument(word: i64) -> Option<Object> {
    get(pumpkin_hybrid_compat::aot::general_runtime::handle_of(word))
}

/// The entity of an object, during the call.
fn entity<'a>(object: &Object) -> Option<&'a dyn EntityBase> {
    match object {
        // SAFETY: the scope holds entities only while the call that lent them runs.
        Object::Entity(entity) | Object::Connection(entity) => Some(unsafe { &**entity }),
        _ => None,
    }
}

fn double(word: i64) -> f64 {
    f64::from_bits(word as u64)
}

fn bits(value: f64) -> i64 {
    value.to_bits() as i64
}

/// The slot a module calls, served on Pumpkin's objects; `None` for one Pumpkin does not
/// model yet, which the module reports as `UNSUPPORTED`.
fn serve(slot: &HostSlot, receiver: Option<u64>, arguments: &[i64]) -> Option<i64> {
    let this = get(receiver);
    let name = slot.name.as_str();
    Some(
        match (slot.class.rsplit('/').next().unwrap_or_default(), name) {
            (_, "isShiftKeyDown") => this
                .as_ref()
                .and_then(entity)
                .is_some_and(|entity| entity.get_entity().is_sneaking())
                .into(),
            (_, "getDeltaMovement") => this.as_ref().and_then(entity).map_or(0, |entity| {
                add(Object::Vec3(entity.get_entity().velocity.load()))
            }),
            (_, "setDeltaMovement") => {
                if let Some(entity) = this.as_ref().and_then(entity) {
                    entity.get_entity().velocity.store(Vector3::new(
                        double(arguments[0]),
                        double(arguments[1]),
                        double(arguments[2]),
                    ));
                }
                0
            }
            ("Vec3", "get.x" | "get.y" | "get.z") => match this {
                Some(Object::Vec3(vector)) => bits(match name {
                    "get.x" => vector.x,
                    "get.y" => vector.y,
                    _ => vector.z,
                }),
                _ => 0,
            },
            (_, "level") => this.as_ref().and_then(entity).map_or(0, |entity| {
                add(Object::World(entity.get_entity().world.load_full()))
            }),
            (_, "damageSources") => add(Object::DamageSources),
            ("DamageSources", "fall") => add(Object::FallDamage),
            // Vanilla `Entity.causeFallDamage(fallDistance, multiplier, source)`; the source is
            // the fall's, which is all a block's `fallOn` passes.
            (_, "causeFallDamage") => {
                let distance = double(arguments[0]) as f32;
                let multiplier = f32::from_bits(arguments[1] as u32);
                this.as_ref()
                    .and_then(entity)
                    .and_then(|entity| {
                        entity
                            .get_living_entity()
                            .map(|living| living.handle_fall_damage(entity, distance, multiplier))
                    })
                    .unwrap_or(false)
                    .into()
            }
            // Vanilla `Block.fallOn`: the fall damage with multiplier 1.
            ("Block", "super.fallOn") => {
                let distance = double(arguments[4]) as f32;
                if let Some(entity) = argument(arguments[3]).as_ref().and_then(entity)
                    && let Some(living) = entity.get_living_entity()
                {
                    living.handle_fall_damage(entity, distance, 1.0);
                }
                0
            }
            ("ServerLevel", "instanceof") => matches!(this, Some(Object::World(_))).into(),
            ("ServerPlayer", "instanceof") => this
                .as_ref()
                .and_then(entity)
                .is_some_and(|entity| entity.get_player().is_some())
                .into(),
            ("ServerLevel", "getChunkSource") => match this {
                Some(Object::World(_)) => add(Object::ChunkSource),
                _ => 0,
            },
            ("ServerLevel", "getBlockState") => match (this, argument(arguments[0])) {
                (Some(Object::World(world)), Some(Object::BlockPos(x, y, z))) => {
                    let position = pumpkin_util::math::position::BlockPos(Vector3::new(x, y, z));
                    add(Object::BlockState(
                        world.get_block_state_id(&position).as_u16(),
                    ))
                }
                _ => return None,
            },
            // Vanilla `BlockStateBase.canBeReplaced()`: the state's own flag.
            ("BlockState", "canBeReplaced") => match this {
                Some(Object::BlockState(id)) => pumpkin_data::BlockState::from_id(
                    pumpkin_data::BlockStateId::from_raw_or_air(id),
                )
                .replaceable()
                .into(),
                _ => return None,
            },
            // A server's level is never the client's.
            ("Level" | "ServerLevel", "isClientSide") => 0,
            (_, "defaultBlockState") => match this {
                Some(Object::Block(block)) => {
                    add(Object::BlockState(block.default_state.id.as_u16()))
                }
                _ => return None,
            },
            ("BlockPos", "<init>") => add(Object::BlockPos(
                arguments[0] as i32,
                arguments[1] as i32,
                arguments[2] as i32,
            )),
            ("BlockPos", "getX" | "getY" | "getZ") => match this {
                Some(Object::BlockPos(x, y, z)) => i64::from(match name {
                    "getX" => x,
                    "getY" => y,
                    _ => z,
                }),
                _ => return None,
            },
            ("BlockPos", "above" | "below" | "offset" | "immutable") => match this {
                Some(Object::BlockPos(x, y, z)) => {
                    let (dx, dy, dz) = match (name, slot.descriptor.as_str()) {
                        ("above", "()Lnet/minecraft/core/BlockPos;") => (0, 1, 0),
                        ("above", _) => (0, arguments[0] as i32, 0),
                        ("below", "()Lnet/minecraft/core/BlockPos;") => (0, -1, 0),
                        ("offset", _) => (
                            arguments[0] as i32,
                            arguments[1] as i32,
                            arguments[2] as i32,
                        ),
                        ("immutable", _) => (0, 0, 0),
                        _ => return None,
                    };
                    add(Object::BlockPos(
                        x.wrapping_add(dx),
                        y.wrapping_add(dy),
                        z.wrapping_add(dz),
                    ))
                }
                _ => return None,
            },
            ("ClientboundSetEntityMotionPacket", "<init>") => argument(arguments[0])
                .as_ref()
                .and_then(entity)
                .map_or(0, |entity| {
                    let entity = entity.get_entity();
                    add(Object::Motion(entity.velocity.load()))
                }),
            ("ServerChunkCache", "sendToTrackingPlayersAndSelf") => {
                if let Some(entity) = argument(arguments[0]).as_ref().and_then(entity) {
                    entity.get_entity().send_velocity_to_watchers();
                    if let Some(player) = entity.get_player() {
                        player.send_own_velocity(entity.get_entity().velocity.load());
                    }
                }
                0
            }
            ("ServerPlayer", "get.connection") => match this {
                Some(Object::Entity(entity)) => add(Object::Connection(entity)),
                _ => 0,
            },
            ("ServerGamePacketListenerImpl", "send") => {
                if let (Some(connection), Some(Object::Motion(velocity))) =
                    (this.as_ref().and_then(entity), argument(arguments[0]))
                    && let Some(player) = connection.get_player()
                {
                    player.send_own_velocity(velocity);
                }
                0
            }
            (_, "set.fallDistance") => {
                if let Some(living) = this
                    .as_ref()
                    .and_then(entity)
                    .and_then(EntityBase::get_living_entity)
                {
                    living.fall_distance.store(double(arguments[0]) as f32);
                }
                0
            }
            _ => return None,
        },
    )
}

/// A Fabric block class whose `fallOn` the general module compiled.
pub(super) struct CompiledBlock {
    pub module: Arc<GeneralModule>,
    pub class: String,
    pub block: &'static Block,
}

impl BlockBehaviour for CompiledBlock {
    fn on_landed_upon(&self, args: OnLandedUponArgs<'_>) {
        if !self.module.has(&self.class, "fallOn", FALL_ON) {
            if let Some(living) = args.entity.get_living_entity() {
                living.handle_fall_damage(args.entity, args.fall_distance, 1.0);
            }
            return;
        }
        // SAFETY: the scope lends the entity only for this call and is cleared before it ends.
        let entity: &'static dyn EntityBase =
            unsafe { std::mem::transmute::<&dyn EntityBase, &'static dyn EntityBase>(args.entity) };
        let position = args
            .entity
            .get_entity()
            .get_block_pos_below_that_affects_my_movement();
        let words = [
            add(Object::Block(self.block)),
            add(Object::World(args.world.clone())),
            add(Object::BlockState(self.block.default_state.id.as_u16())),
            add(Object::BlockPos(position.0.x, position.0.y, position.0.z)),
            add(Object::Entity(entity)),
            bits(f64::from(args.fall_distance)),
        ];
        let outcome = self.module.call(&self.class, "fallOn", FALL_ON, &words);
        SCOPE.with(|scope| scope.borrow_mut().clear());
        match outcome {
            Ok((0, _)) => {}
            Ok((status, _)) => {
                tracing::warn!("{}.fallOn terminó con el estado {status}", self.class)
            }
            Err(error) => tracing::warn!("{}.fallOn: {error}", self.class),
        }
    }
}

/// Loads the general module of a JAR with block classes and serves its host slots.
pub(super) fn load(jar: &std::path::Path) -> Result<Arc<GeneralModule>> {
    let (directory, _) = pumpkin_hybrid_compat::aot::general_cached(
        jar,
        std::path::Path::new(".aot-cache/general"),
        &[],
    )?;
    Ok(Arc::new(GeneralModule::load(&directory, Box::new(serve))?))
}

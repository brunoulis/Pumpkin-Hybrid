//! Sends Filament item displays through the owning mob's Java tracking lifecycle.

use std::ops::Range;
use std::sync::{Arc, Mutex, PoisonError};

use pumpkin_core::{
    entity::{
        Entity,
        decoration::display::{QuaternionfSerializer, Vector3fSerializer},
    },
    net::{ClientPlatform, java::JavaClient},
    world::{
        World,
        entity_tracker::{JavaEntityProjection, TrackedEntity},
    },
};
use pumpkin_data::{
    attributes::Attributes,
    data_component_impl::{DyedColorImpl, ItemModelImpl},
    entity::EntityType,
    item::Item,
    item_stack::ItemStack,
    packet::CURRENT_MC_VERSION,
    tracked_data::{display, entity, interaction, item_display, slime},
};
use pumpkin_hybrid_compat::{
    Result,
    worldgen::{
        filament_animation::{AnimationClip, PartPose},
        filament_blueprint::BlueprintPart,
    },
};
use pumpkin_protocol::{
    ClientPacket,
    codec::{item_stack_seralizer::ItemStackSerializer, var_int::VarInt},
    java::client::play::{
        CEntityPositionSync, CSetEntityMetadata, CSpawnEntity, CUpdateAttributes, Metadata,
        Property,
    },
};
use pumpkin_util::math::vector3::Vector3;
use uuid::Uuid;

const INVISIBLE: i8 = 0x20;
const HEAD_CONTEXT: u8 = 5;
const INTERPOLATION_TICKS: i32 = 2;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Collider {
    size: i32,
    tiny: bool,
}

impl Collider {
    fn from_dimensions([width, height]: [f32; 2]) -> Self {
        let size = (width.min(height) / 2.04 / 0.255).floor() as i32;
        Self {
            size: size.max(1),
            tiny: size == 0,
        }
    }

    fn metadata(self, id: i32, spawning: bool) -> Result<CSetEntityMetadata> {
        let mut buffer = Vec::with_capacity(18);
        let version = &CURRENT_MC_VERSION;
        if spawning {
            Metadata::new(entity::DATA_SHARED_FLAGS_ID, INVISIBLE).write(&mut buffer, version)?;
            Metadata::new(entity::SILENT, true).write(&mut buffer, version)?;
            Metadata::new(entity::NO_GRAVITY, true).write(&mut buffer, version)?;
        }
        Metadata::new(slime::ID_SIZE, VarInt(self.size)).write(&mut buffer, version)?;
        buffer.push(255);
        Ok(CSetEntityMetadata::new(
            VarInt(id),
            buffer.into_boxed_slice(),
        ))
    }

    fn minimum_scale(id: i32) -> CUpdateAttributes {
        CUpdateAttributes::new(
            VarInt(id),
            vec![Property::new(
                VarInt(i32::from(Attributes::SCALE.id)),
                0.01,
                Vec::new(),
            )],
        )
    }
}

pub(super) struct DisplayModel {
    metadata: Vec<Box<[u8]>>,
    part_count: i32,
    rest: Vec<PartPose>,
    clips: [Option<AnimationClip>; 2],
    height: f32,
}

impl DisplayModel {
    pub(super) fn compile(
        parts: &[BlueprintPart],
        [width, height]: [f32; 2],
        clips: [Option<AnimationClip>; 2],
    ) -> Result<Arc<Self>> {
        let metadata = parts
            .iter()
            .map(|part| {
                let mut item = ItemStack::new(1, &Item::LEATHER_HORSE_ARMOR);
                item.set_data_component(ItemModelImpl {
                    id: part.item_model.clone().into(),
                });
                item.set_data_component(DyedColorImpl { rgb: -1 });

                let v = &CURRENT_MC_VERSION;
                let mut buffer = Vec::new();
                Metadata::new(entity::DATA_SHARED_FLAGS_ID, INVISIBLE).write(&mut buffer, v)?;
                Metadata::new(display::INTERPOLATION_DURATION, VarInt(INTERPOLATION_TICKS))
                    .write(&mut buffer, v)?;
                Metadata::new(display::TELEPORT_DURATION, VarInt(INTERPOLATION_TICKS))
                    .write(&mut buffer, v)?;
                write_pose(&mut buffer, part.pose, height)?;
                Metadata::new(display::WIDTH, width * 2.0).write(&mut buffer, v)?;
                Metadata::new(display::HEIGHT, -height - 1.0).write(&mut buffer, v)?;
                Metadata::new(item_display::ITEM, ItemStackSerializer::from(item))
                    .write(&mut buffer, v)?;
                Metadata::new(item_display::ITEM_DISPLAY, HEAD_CONTEXT).write(&mut buffer, v)?;
                buffer.push(255);
                Ok(buffer.into_boxed_slice())
            })
            .collect::<Result<_>>()?;
        Ok(Arc::new(Self {
            metadata,
            part_count: i32::try_from(parts.len())?,
            rest: parts.iter().map(|part| part.pose).collect(),
            clips,
            height,
        }))
    }
    fn pose(&self, frame: Option<(usize, usize)>) -> &[PartPose] {
        frame
            .and_then(|(clip, tick)| self.clips[clip].as_ref()?.frame(tick))
            .unwrap_or(&self.rest)
    }
}

fn write_pose(buffer: &mut Vec<u8>, pose: PartPose, height: f32) -> Result<()> {
    let [x, y, z] = pose.translation;
    let [qx, qy, qz, qw] = pose.rotation;
    let scale = pose.scale;
    let version = &CURRENT_MC_VERSION;
    Metadata::new(
        display::TRANSLATION,
        Vector3fSerializer(x, y - (height - 0.01), z),
    )
    .write(&mut *buffer, version)?;
    Metadata::new(display::SCALE, Vector3fSerializer(scale, scale, scale))
        .write(&mut *buffer, version)?;
    Metadata::new(
        display::LEFT_ROTATION,
        QuaternionfSerializer(qx, qy, qz, qw),
    )
    .write(buffer, version)?;
    Ok(())
}

fn animation_metadata(id: i32, pose: PartPose, height: f32) -> Result<CSetEntityMetadata> {
    let mut buffer = Vec::with_capacity(50);
    Metadata::new(
        display::DATA_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS_ID,
        VarInt(0),
    )
    .write(&mut buffer, &CURRENT_MC_VERSION)?;
    write_pose(&mut buffer, pose, height)?;
    buffer.push(255);
    Ok(CSetEntityMetadata::new(
        VarInt(id),
        buffer.into_boxed_slice(),
    ))
}

#[derive(Default)]
struct Playback {
    previous_position: Option<Vector3<f64>>,
    walk_speed: f32,
    ticks: [usize; 2],
    frame: Option<(usize, usize)>,
}

impl Playback {
    fn advance(&mut self, position: Vector3<f64>, clips: &[Option<AnimationClip>; 2]) {
        let previous = self.previous_position.replace(position).unwrap_or(position);
        let delta = position - previous;
        let distance = delta.x.hypot(delta.z) as f32;
        let target = (distance * 4.0).min(1.0);
        self.walk_speed += (target - self.walk_speed) * 0.4;

        let index = usize::from(self.walk_speed > 0.02);
        let Some(clip) = &clips[index] else {
            self.frame = None;
            return;
        };
        let tick = self.ticks[index];
        if clip.frame(tick).is_some() {
            self.frame = Some((index, tick));
            self.ticks[index] = tick.saturating_add(1);
        } else {
            self.frame = None;
            self.ticks[index] = 0;
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Anchor {
    position: Vector3<f64>,
    yaw: f32,
    size: [f32; 2],
}

impl Anchor {
    fn of(owner: &Entity) -> Self {
        let mut position = owner.pos.load();
        let dimensions = owner.entity_dimension.load();
        position.y += f64::from(dimensions.height);
        Self {
            position,
            yaw: owner.body_yaw.load(),
            size: [dimensions.width, dimensions.height],
        }
    }
}

pub(super) struct Projection {
    model: Arc<DisplayModel>,
    first_id: i32,
    playback: Mutex<Playback>,
    last_sent: Mutex<(Option<Anchor>, Option<(usize, usize)>)>,
}

impl Projection {
    pub(super) fn new(model: Arc<DisplayModel>) -> Self {
        Self {
            first_id: Entity::reserve_ids(model.part_count + 2),
            model,
            playback: Mutex::new(Playback::default()),
            last_sent: Mutex::new((None, None)),
        }
    }

    pub(super) fn advance(&self, owner: &Entity) {
        self.playback
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .advance(owner.pos.load(), &self.model.clips);
    }

    fn frame(&self) -> Option<(usize, usize)> {
        self.playback
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .frame
    }

    fn display_ids(&self) -> Range<i32> {
        self.first_id + 2..self.first_id + 2 + self.model.part_count
    }

    fn hitbox_metadata(&self, [width, height]: [f32; 2]) -> Result<CSetEntityMetadata> {
        let id = VarInt(self.first_id);
        let mut buffer = Vec::with_capacity(15);
        Metadata::new(interaction::WIDTH, width).write(&mut buffer, &CURRENT_MC_VERSION)?;
        Metadata::new(interaction::HEIGHT, height).write(&mut buffer, &CURRENT_MC_VERSION)?;
        buffer.push(255);
        Ok(CSetEntityMetadata::new(id, buffer.into_boxed_slice()))
    }

    fn spawn_auxiliary(owner: &Entity, client: &JavaClient, id: i32, entity_type: &EntityType) {
        let uuid = Uuid::from_u128(owner.entity_uuid.as_u128() ^ u128::from(id as u32));
        send(
            client,
            &CSpawnEntity::new(
                VarInt(id),
                uuid,
                VarInt(i32::from(entity_type.id)),
                owner.pos.load(),
                0.0,
                0.0,
                0.0,
                VarInt(0),
                Vector3::default(),
            ),
        );
    }

    fn spawn_auxiliaries(&self, owner: &Entity, client: &JavaClient, size: [f32; 2]) -> Result<()> {
        let hitbox = self.hitbox_metadata(size)?;
        let collider = Collider::from_dimensions(size);
        let collider_id = self.first_id + 1;
        let metadata = collider.metadata(collider_id, true)?;
        Self::spawn_auxiliary(owner, client, self.first_id, &EntityType::INTERACTION);
        send(client, &hitbox);
        Self::spawn_auxiliary(owner, client, collider_id, &EntityType::SLIME);
        send(client, &metadata);
        Ok(())
    }
}

fn send(client: &JavaClient, packet: &impl ClientPacket) {
    if let Ok(data) = client.serialize_packet(packet) {
        client.try_enqueue_packet(data);
    }
}

impl JavaEntityProjection for Projection {
    fn part_ids(&self) -> Range<i32> {
        self.first_id..self.display_ids().end
    }

    fn interaction_ids(&self) -> Range<i32> {
        self.first_id..self.first_id + 2
    }

    fn passenger_ids(&self) -> Range<i32> {
        self.first_id + 1..self.first_id + 2
    }

    fn spawn(&self, owner: &Entity, client: &JavaClient) {
        if client.version.load() != CURRENT_MC_VERSION {
            return;
        }
        let anchor = Anchor::of(owner);
        if let Err(error) = self.spawn_auxiliaries(owner, client, anchor.size) {
            eprintln!("Filament auxiliary entity metadata: {error}");
        }
        let poses = self.model.pose(self.frame());
        for ((id, metadata), (pose, rest)) in self
            .display_ids()
            .zip(&self.model.metadata)
            .zip(poses.iter().zip(&self.model.rest))
        {
            // Stable for every viewer of this mob, with no separately saved entity.
            let uuid = Uuid::from_u128(owner.entity_uuid.as_u128() ^ u128::from(id as u32));
            let packet = CSpawnEntity::new(
                VarInt(id),
                uuid,
                VarInt(i32::from(EntityType::ITEM_DISPLAY.id)),
                anchor.position,
                0.0,
                anchor.yaw,
                0.0,
                VarInt(0),
                Vector3::default(),
            );
            send(client, &packet);
            send(
                client,
                &CSetEntityMetadata::new(VarInt(id), metadata.clone()),
            );
            if pose != rest
                && let Ok(packet) = animation_metadata(id, *pose, self.model.height)
            {
                send(client, &packet);
            }
        }
        self.last_sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .0
            .get_or_insert(anchor);
    }

    fn sync(&self, owner: &Entity, tracked: &TrackedEntity, world: &World) {
        if !tracked.has_viewers() {
            // A scale packet for current viewers must not be replayed on a later pairing.
            *self
                .last_sent
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = (None, None);
            return;
        }
        let anchor = Anchor::of(owner);
        let frame = self.frame();
        let (previous_anchor, previous_frame) = {
            let mut last = self
                .last_sent
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            std::mem::replace(&mut *last, (Some(anchor), frame))
        };
        let is_java = |player: &pumpkin_core::entity::player::Player| matches!(player.client.as_ref(), ClientPlatform::Java(client) if client.version.load() == CURRENT_MC_VERSION);
        if previous_anchor.is_none_or(|previous| previous.size != anchor.size) {
            if let Ok(packet) = self.hitbox_metadata(anchor.size) {
                tracked.send_to_tracking_players_filtered(&packet, world, is_java);
            }
            let collider = Collider::from_dimensions(anchor.size);
            let previous = previous_anchor.map(|anchor| Collider::from_dimensions(anchor.size));
            let id = self.first_id + 1;
            if previous.is_some_and(|previous| previous.size != collider.size)
                && let Ok(packet) = collider.metadata(id, false)
            {
                tracked.send_to_tracking_players_filtered(&packet, world, is_java);
            }
            // BIL sends its minimum scale only to current viewers on a dimension change.
            if previous.is_some() && collider.tiny {
                tracked.send_to_tracking_players_filtered(
                    &Collider::minimum_scale(id),
                    world,
                    is_java,
                );
            }
        }
        if previous_anchor.is_none_or(|previous| previous.position != anchor.position) {
            let packet = CEntityPositionSync::new(
                VarInt(self.first_id),
                owner.pos.load(),
                Vector3::default(),
                0.0,
                0.0,
                false,
            );
            tracked.send_to_tracking_players_filtered(&packet, world, is_java);
        }
        if previous_anchor != Some(anchor) {
            for id in self.display_ids() {
                let packet = CEntityPositionSync::new(
                    VarInt(id),
                    anchor.position,
                    Vector3::default(),
                    anchor.yaw,
                    0.0,
                    false,
                );
                tracked.send_to_tracking_players_filtered(&packet, world, is_java);
            }
        }
        if previous_frame != frame {
            let previous = self.model.pose(previous_frame);
            let next = self.model.pose(frame);
            for (id, (old, pose)) in self.display_ids().zip(previous.iter().zip(next)) {
                if old != pose
                    && let Ok(packet) = animation_metadata(id, *pose, self.model.height)
                {
                    tracked.send_to_tracking_players_filtered(&packet, world, is_java);
                }
            }
        }
    }
}

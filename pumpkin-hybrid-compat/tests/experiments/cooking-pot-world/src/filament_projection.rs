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
    data_component_impl::{DyedColorImpl, ItemModelImpl},
    entity::EntityType,
    item::Item,
    item_stack::ItemStack,
    packet::CURRENT_MC_VERSION,
    tracked_data::{display, entity, item_display},
};
use pumpkin_hybrid_compat::{Result, worldgen::filament_blueprint::BlueprintPart};
use pumpkin_protocol::{
    ClientPacket,
    codec::{item_stack_seralizer::ItemStackSerializer, var_int::VarInt},
    java::client::play::{CEntityPositionSync, CSetEntityMetadata, CSpawnEntity, Metadata},
};
use pumpkin_util::math::vector3::Vector3;
use uuid::Uuid;

const INVISIBLE: i8 = 0x20;
const HEAD_CONTEXT: u8 = 5;
const INTERPOLATION_TICKS: i32 = 2;

pub(super) struct DisplayModel {
    metadata: Vec<Box<[u8]>>,
    part_count: i32,
}

impl DisplayModel {
    pub(super) fn compile(parts: &[BlueprintPart], [width, height]: [f32; 2]) -> Result<Arc<Self>> {
        let metadata = parts
            .iter()
            .map(|part| {
                let mut item = ItemStack::new(1, &Item::LEATHER_HORSE_ARMOR);
                item.set_data_component(ItemModelImpl {
                    id: part.item_model.clone().into(),
                });
                item.set_data_component(DyedColorImpl { rgb: -1 });

                let [x, y, z] = part.translation;
                let [qx, qy, qz, qw] = part.rotation;
                let scale = part.scale;
                let v = &CURRENT_MC_VERSION;
                let mut buffer = Vec::new();
                Metadata::new(entity::DATA_SHARED_FLAGS_ID, INVISIBLE).write(&mut buffer, v)?;
                Metadata::new(display::INTERPOLATION_DURATION, VarInt(INTERPOLATION_TICKS))
                    .write(&mut buffer, v)?;
                Metadata::new(display::TELEPORT_DURATION, VarInt(INTERPOLATION_TICKS))
                    .write(&mut buffer, v)?;
                Metadata::new(
                    display::TRANSLATION,
                    Vector3fSerializer(x, y - (height - 0.01), z),
                )
                .write(&mut buffer, v)?;
                Metadata::new(display::SCALE, Vector3fSerializer(scale, scale, scale))
                    .write(&mut buffer, v)?;
                Metadata::new(
                    display::LEFT_ROTATION,
                    QuaternionfSerializer(qx, qy, qz, qw),
                )
                .write(&mut buffer, v)?;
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
        }))
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Anchor {
    position: Vector3<f64>,
    yaw: f32,
}

impl Anchor {
    fn of(owner: &Entity) -> Self {
        let mut position = owner.pos.load();
        position.y += f64::from(owner.height());
        Self {
            position,
            yaw: owner.body_yaw.load(),
        }
    }
}

pub(super) struct Projection {
    model: Arc<DisplayModel>,
    first_id: i32,
    last_anchor: Mutex<Option<Anchor>>,
}

impl Projection {
    pub(super) fn new(model: Arc<DisplayModel>) -> Self {
        Self {
            first_id: Entity::reserve_ids(model.part_count),
            model,
            last_anchor: Mutex::new(None),
        }
    }
}

fn send(client: &JavaClient, packet: &impl ClientPacket) {
    if let Ok(data) = client.serialize_packet(packet) {
        client.try_enqueue_packet(data);
    }
}

impl JavaEntityProjection for Projection {
    fn part_ids(&self) -> Range<i32> {
        self.first_id..self.first_id + self.model.part_count
    }

    fn spawn(&self, owner: &Entity, client: &JavaClient) {
        if client.version.load() != CURRENT_MC_VERSION {
            return;
        }
        let anchor = Anchor::of(owner);
        for (id, metadata) in self.part_ids().zip(&self.model.metadata) {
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
        }
    }

    fn sync(&self, owner: &Entity, tracked: &TrackedEntity, world: &World) {
        if !tracked.has_viewers() {
            return;
        }
        let anchor = Anchor::of(owner);
        {
            let mut last = self
                .last_anchor
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if last.replace(anchor) == Some(anchor) {
                return;
            }
        }
        for id in self.part_ids() {
            let packet = CEntityPositionSync::new(
                VarInt(id),
                anchor.position,
                Vector3::default(),
                anchor.yaw,
                0.0,
                false,
            );
            tracked.send_to_tracking_players_filtered(&packet, world, |player| {
                matches!(player.client.as_ref(), ClientPlatform::Java(client) if client.version.load() == CURRENT_MC_VERSION)
            });
        }
    }
}

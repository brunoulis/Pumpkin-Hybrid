use pumpkin_core::{
    block::{
        BlockBehaviour, NormalUseArgs,
        registry::{BlockActionResult, install_dynamic_uses},
    },
    entity::EntityBase,
    world::BlockFlags,
};
use pumpkin_data::{
    Block,
    block_registry::{BlockDrops, BlockRegistration, ShapeDefinition},
    item::Item,
    item_registry::ItemRegistration,
    packet::CURRENT_MC_VERSION,
};
use pumpkin_hybrid_compat::{
    Result,
    aot::mining_portal::{
        ATTACHMENT, PortalKind, PortalTrip, PreparedMiningPortals, prepare_mining_portals,
    },
};
use pumpkin_util::math::{position::BlockPos, vector3::Vector3};
use std::{
    collections::HashSet,
    path::Path,
    sync::{Arc, Mutex},
};

#[derive(Default)]
struct BusyPlayers(Mutex<HashSet<u128>>);

struct TripGuard(Arc<BusyPlayers>, u128);

impl Drop for TripGuard {
    fn drop(&mut self) {
        self.0
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&self.1);
    }
}

struct Portal {
    kind: PortalKind,
    module: Arc<PreparedMiningPortals>,
    busy: Arc<BusyPlayers>,
}

pub(super) fn register(jar: &Path) -> Result<()> {
    let module = Arc::new(prepare_mining_portals(jar, Path::new(".aot-cache"))?);
    let busy = Arc::new(BusyPlayers::default());
    let mut behaviours = Vec::new();
    for kind in PortalKind::ALL {
        let key = kind.block();
        let block = Block::register_dynamic(BlockRegistration {
            key: key.into(),
            properties: Vec::new(),
            default_state: Vec::new(),
            hardness: 2.0,
            blast_resistance: 2.0,
            requires_correct_tool: true,
            sound_type: "metal".into(),
            luminance: 0,
            can_occlude: true,
            replaceable: false,
            map_color: 0,
            collision_shape: ShapeDefinition::FullCube,
            selection_shape: ShapeDefinition::FullCube,
            connect_rules: Vec::new(),
            drops: BlockDrops::SelfItem,
            tags: vec!["minecraft:mineable/pickaxe".into()],
        })?;
        let item = Item::register_dynamic(ItemRegistration {
            key: key.into(),
            components: Vec::new(),
            max_stack_size: Some(64),
        })?;
        Block::link_dynamic_item(key, item.id)?;
        let behaviour: Arc<dyn BlockBehaviour> = Arc::new(Portal {
            kind,
            module: module.clone(),
            busy: busy.clone(),
        });
        behaviours.push((block.id, behaviour));
    }
    install_dynamic_uses(behaviours)?;
    println!(
        "Every Mining Dimension ELF: {} (cache hit: {})",
        module.module.display(),
        module.cache_hit
    );
    Ok(())
}

impl BlockBehaviour for Portal {
    fn normal_use(&self, args: NormalUseArgs<'_>) -> BlockActionResult {
        let clicked = *args.position;
        let player = args.player.clone();
        let source = args.world.clone();
        let return_position = player.fabric_attachment_long(ATTACHMENT).map_or_else(
            || BlockPos(player.position().floor_to_i32()),
            |packed| BlockPos::from_long_for_version(packed, &CURRENT_MC_VERSION),
        );
        let coords = |pos: BlockPos| [pos.0.x, pos.0.y, pos.0.z];
        let Some(trip) = self.module.trip(
            self.kind,
            source.dimension.minecraft_name,
            coords(clicked),
            coords(return_position),
        ) else {
            return BlockActionResult::Pass;
        };
        let (enter, name, [x, y, z]) = match trip {
            PortalTrip::Enter(pos) => (true, self.kind.dimension(), pos),
            PortalTrip::Return(pos) => (false, "minecraft:overworld", pos),
        };
        let Some(destination) = args
            .server
            .worlds
            .load()
            .iter()
            .find(|world| world.dimension.minecraft_name == name)
            .cloned()
        else {
            return BlockActionResult::Fail;
        };
        let id = player.gameprofile.id.as_u128();
        if !self
            .busy
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(id)
        {
            return BlockActionResult::Consume;
        }
        let guard = TripGuard(self.busy.clone(), id);
        let portal_state = args.block.default_state.id;
        let position = Vector3::new(x, y, z);
        let arrival = BlockPos(position.floor_to_i32());
        args.server.spawn_task(async move {
            let _guard = guard;
            if enter {
                destination
                    .level
                    .get_or_fetch_chunk(arrival.chunk_position(), |_| ())
                    .await;
            }
            if !Arc::ptr_eq(&player.world(), &source)
                || source.get_player_by_uuid(player.gameprofile.id).is_none()
            {
                return;
            }
            if enter {
                destination.set_block_state(&arrival, portal_state, BlockFlags::NOTIFY_ALL);
                player.set_fabric_attachment_long(ATTACHMENT, clicked.as_long());
            }
            let entity = player.get_entity();
            player
                .teleport_world(
                    destination,
                    position,
                    Some(entity.yaw.load()),
                    Some(entity.pitch.load()),
                )
                .await;
        });
        BlockActionResult::Success
    }
}

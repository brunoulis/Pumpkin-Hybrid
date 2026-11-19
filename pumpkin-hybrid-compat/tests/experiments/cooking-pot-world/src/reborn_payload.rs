use pumpkin_core::{
    plugin::{
        BoxFuture, EventHandler,
        api::{
            Context, EventPriority, Plugin, PluginFuture,
            player::player_custom_payload::PlayerCustomPayloadEvent,
        },
    },
    server::Server,
};
use pumpkin_data::packet::CURRENT_MC_VERSION;
use pumpkin_hybrid_compat::aot::RebornPowerMode;
use pumpkin_protocol::ser::NetworkReadExt;
use pumpkin_util::math::position::BlockPos;
use std::{io::Cursor, path::PathBuf, sync::Arc};

use super::{
    aot_plugins::{PilotLoader, metadata},
    generator::POWER_IO,
    menu,
};

const CHANNEL: &str = "reborncore:set_redstone_state";

pub(super) fn loader(jar: PathBuf) -> PilotLoader {
    PilotLoader::new(
        jar,
        Vec::new(),
        Arc::new(RebornPayload),
        metadata(
            "RebornCore",
            "6.2.1",
            "Handle supported Tech Reborn menu updates.",
        ),
    )
}

struct RebornPayload;

impl Plugin for RebornPayload {
    fn on_load(&self, context: Arc<Context>) -> PluginFuture<'_, Result<(), String>> {
        Box::pin(async move {
            context.register_event::<PlayerCustomPayloadEvent, _>(
                Arc::new(Self),
                EventPriority::Normal,
                true,
            );
            Ok(())
        })
    }
}

impl EventHandler<PlayerCustomPayloadEvent> for RebornPayload {
    fn handle_blocking<'a>(
        &'a self,
        _server: &'a Arc<Server>,
        event: &'a mut PlayerCustomPayloadEvent,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if event.channel == CHANNEL
                && let Some((pos, mode)) = decode(&event.data)
            {
                menu::set_generator_power_mode(&event.player, pos, mode);
            }
        })
    }
}

fn decode(data: &[u8]) -> Option<(BlockPos, RebornPowerMode)> {
    // Fixed position and ordinal with a UTF-8 element name in between.
    let element_length = POWER_IO.len();
    if data.len() != 8 + 1 + element_length + 4
        || usize::from(data[8]) != element_length
        || data[9..9 + element_length] != *POWER_IO.as_bytes()
    {
        return None;
    }
    let pos = Cursor::new(data).get_block_pos(&CURRENT_MC_VERSION).ok()?;
    let mode = RebornPowerMode::from_id(i32::from_be_bytes(
        data[9 + element_length..].try_into().ok()?,
    ))?;
    Some((pos, mode))
}

#[test]
fn power_packet_accepts_only_the_original_element_and_known_states() {
    use pumpkin_protocol::ser::NetworkWriteExt;

    let pos = BlockPos::new(-5, 150, 9);
    let mut payload = Vec::new();
    payload.write_block_pos(&pos, &CURRENT_MC_VERSION).unwrap();
    payload.write_string(POWER_IO).unwrap();
    payload.write_i32(2).unwrap();
    assert_eq!(decode(&payload), Some((pos, RebornPowerMode::EnabledOff)));
    assert_eq!(decode(&payload[..payload.len() - 1]), None);
    let mut invalid = payload.clone();
    *invalid.last_mut().unwrap() = 3;
    assert_eq!(decode(&invalid), None);
    invalid = payload;
    invalid[9] = b'x';
    assert_eq!(decode(&invalid), None);
}

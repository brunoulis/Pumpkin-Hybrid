//! See `Cargo.toml`.
use std::sync::Mutex;

use pumpkin_plugin_api::{
    Context, FromIntoEvent, Plugin, PluginMetadata, Server,
    events::{EventHandler, EventPriority, server::ServerTickEndEvent},
    register_plugin,
};

const BATCH: usize = 200;

struct Recorder;

/// First tick of the batch and the durations in microseconds.
static TICKS: Mutex<(i32, Vec<u32>)> = Mutex::new((0, Vec::new()));

struct Record;

impl EventHandler<ServerTickEndEvent> for Record {
    fn handle(&self, _server: Server, event: <ServerTickEndEvent as FromIntoEvent>::Data) -> <ServerTickEndEvent as FromIntoEvent>::Data {
        let mut ticks = TICKS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if ticks.1.is_empty() {
            ticks.0 = event.tick;
        }
        ticks.1.push((event.duration_nanos / 1000) as u32);
        if ticks.1.len() == BATCH {
            let line = ticks.1.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
            tracing::info!("TICKS {} {line}", ticks.0);
            ticks.1.clear();
        }
        event
    }
}

impl Plugin for Recorder {
    fn new() -> Self {
        Recorder
    }

    fn metadata(&self) -> PluginMetadata {
        PluginMetadata {
            name: "tickrecorder".into(),
            version: "0.1.0".into(),
            authors: vec![],
            description: "Records every tick's duration".into(),
            dependencies: vec![],
            permissions: vec![],
        }
    }

    fn on_load(&self, context: Context) -> pumpkin_plugin_api::Result<()> {
        context.register_event_handler::<ServerTickEndEvent, _>(Record, EventPriority::Lowest, false)?;
        Ok(())
    }
}

register_plugin!(Recorder);

//! See `Cargo.toml`.
use pumpkin_plugin_api::{
    Context, Plugin, PluginMetadata, Server,
    command::{Command, CommandError, CommandSender, ConsumedArgs},
    commands::CommandHandler,
    events::{
        EventHandler, EventPriority,
        player::{PlayerJoinEvent, PlayerPermissionCheckEvent},
    },
    permission::{Permission, PermissionDefault},
    register_plugin,
    text::TextComponent,
};

struct Probe;

struct Ping;

impl CommandHandler for Ping {
    fn handle(&self, sender: CommandSender, _server: Server, _args: ConsumedArgs) -> Result<i32, CommandError> {
        sender.send_system_message(TextComponent::text("pong from wasm"));
        Ok(1)
    }
}

struct Greet;

impl EventHandler<PlayerJoinEvent> for Greet {
    fn handle(&self, _server: Server, event: <PlayerJoinEvent as pumpkin_plugin_api::FromIntoEvent>::Data) -> <PlayerJoinEvent as pumpkin_plugin_api::FromIntoEvent>::Data {
        event.player.send_system_message(TextComponent::text("wasm says hello"), false);
        event
    }
}

/// Grants BetterWarps' `bw.use`, which only operators have by default.
struct GrantWarps;

impl EventHandler<PlayerPermissionCheckEvent> for GrantWarps {
    fn handle(&self, _server: Server, mut event: <PlayerPermissionCheckEvent as pumpkin_plugin_api::FromIntoEvent>::Data) -> <PlayerPermissionCheckEvent as pumpkin_plugin_api::FromIntoEvent>::Data {
        if event.permission == "BetterWarps:bw.use" {
            event.permission_result = true;
        }
        event
    }
}

impl Plugin for Probe {
    fn new() -> Self {
        Probe
    }

    fn metadata(&self) -> PluginMetadata {
        PluginMetadata {
            name: "wasmprobe".into(),
            version: "0.1.0".into(),
            authors: vec![],
            description: "Coexistence probe".into(),
            dependencies: vec![],
            permissions: vec![],
        }
    }

    fn on_load(&self, context: Context) -> pumpkin_plugin_api::Result<()> {
        context
            .register_permission(&Permission {
                node: "wasmprobe:ping".into(),
                description: "Use /wasmping".into(),
                default: PermissionDefault::Allow,
                children: vec![],
            })
            .map_err(|error| error.to_string())?;
        context.register_command(Command::new(&["wasmping".into()], "Replies pong").execute(Ping), "wasmprobe:ping");
        context.register_event_handler::<PlayerJoinEvent, _>(Greet, EventPriority::Normal, true)?;
        context.register_event_handler::<PlayerPermissionCheckEvent, _>(GrantWarps, EventPriority::Normal, true)?;
        Ok(())
    }
}

register_plugin!(Probe);

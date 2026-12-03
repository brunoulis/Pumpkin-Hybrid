use pumpkin_core::{
    plugin::{
        BoxFuture, EventRwHandler,
        api::{
            Context, EventPriority, Plugin, PluginFuture,
            player::player_command_preprocess::PlayerCommandPreprocessEvent,
        },
    },
    server::Server,
};
use pumpkin_hybrid_compat::{
    Result,
    aot::{CommandFilterMode, PreparedCommandBlocker, prepare_command_blocker},
};
use pumpkin_util::{
    PermissionLvl,
    permission::{Permission, PermissionDefault},
    text::TextComponent,
};
use serde::Deserialize;
use std::{fs::File, io::Read, path::Path, sync::Arc};

pub const NAME: &str = "CommandBlocker";
const CONFIG: &str = "plugins/CommandBlocker/config.yml";

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct Settings {
    mode: String,
    commands: Vec<String>,
    #[serde(default)]
    message: String,
    #[serde(default)]
    action_bar: String,
    #[serde(default)]
    hide_colon_commands: bool,
}

pub struct CommandBlocker {
    pub module: Arc<PreparedCommandBlocker>,
    filter: Arc<Filter>,
}

struct Filter {
    module: Arc<PreparedCommandBlocker>,
    mode: CommandFilterMode,
    rules: Vec<String>,
    bypass: String,
    chat: Option<TextComponent>,
    action_bar: Option<TextComponent>,
}

impl CommandBlocker {
    pub fn prepare(jar: &Path, cache: &Path) -> Result<Self> {
        let file = File::open(CONFIG).map_err(|error| format!("{CONFIG}: {error}"))?;
        let mut text = String::new();
        const LIMIT: u64 = 64 * 1024;
        file.take(LIMIT + 1).read_to_string(&mut text)?;
        if text.len() as u64 > LIMIT {
            return Err(format!("{CONFIG} supera los {LIMIT} bytes").into());
        }
        let settings: Settings =
            serde_saphyr::from_str(&text).map_err(|error| format!("{CONFIG}: {error}"))?;
        let mode = if settings.mode.eq_ignore_ascii_case("blacklist") {
            CommandFilterMode::Blacklist
        } else if settings.mode.eq_ignore_ascii_case("whitelist") {
            CommandFilterMode::Whitelist
        } else {
            return Err(format!("{CONFIG}: Mode debe ser BLACKLIST o WHITELIST").into());
        };
        if settings.hide_colon_commands {
            return Err(format!(
                "{CONFIG}: HideColonCommands requiere el adaptador de autocompletado"
            )
            .into());
        }
        if settings.commands.len() > 1024
            || settings.commands.iter().any(|rule| {
                let command = rule.strip_prefix('/').unwrap_or(rule);
                command.is_empty()
                    || !command.is_ascii()
                    || command.starts_with(' ')
                    || command.bytes().any(|byte| byte.is_ascii_control())
            })
        {
            return Err(
                format!("{CONFIG}: Commands admite hasta 1024 reglas ASCII de una línea").into(),
            );
        }
        let module = Arc::new(
            prepare_command_blocker(jar, cache)
                .map_err(|error| format!("CommandBlocker AOT en {}: {error}", jar.display()))?,
        );
        let filter = Arc::new(Filter {
            bypass: format!("{NAME}:{}", module.bypass_permission()),
            module: module.clone(),
            mode,
            rules: settings.commands,
            chat: (!settings.message.is_empty()).then(|| TextComponent::text(settings.message)),
            action_bar: (!settings.action_bar.is_empty())
                .then(|| TextComponent::text(settings.action_bar)),
        });
        Ok(Self { module, filter })
    }
}

impl Plugin for CommandBlocker {
    fn on_load(&self, context: Arc<Context>) -> PluginFuture<'_, std::result::Result<(), String>> {
        Box::pin(async move {
            let bypass = &self.filter.bypass;
            if context.permission_manager.get_permission(bypass).is_none() {
                context.register_permission(Permission::new(
                    bypass,
                    "Bypass CommandBlocker filters.",
                    PermissionDefault::Op(PermissionLvl::One),
                ))?;
            }
            context.register_event_blocking::<PlayerCommandPreprocessEvent, _>(
                self.filter.clone(),
                EventPriority::Highest,
            );
            Ok(())
        })
    }
}

impl EventRwHandler<PlayerCommandPreprocessEvent> for Filter {
    fn handle<'a>(
        &'a self,
        server: &'a Arc<Server>,
        event: &'a mut PlayerCommandPreprocessEvent,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if event.cancelled {
                return;
            }
            let bypass = event.player.has_permission(server, &self.bypass);
            let dispatcher = server.command_dispatcher.load();
            let command = dispatch_input(&event.command, |name| dispatcher.has_command(name));
            if self.module.blocks(self.mode, bypass, command, &self.rules) {
                event.cancelled = true;
                if let Some(chat) = &self.chat {
                    event.player.send_system_message(chat);
                }
                if let Some(action_bar) = &self.action_bar {
                    event.player.send_system_message_raw(action_bar, true);
                }
            }
        })
    }
}

fn dispatch_input(input: &str, registered: impl Fn(&str) -> bool) -> &str {
    // Match CommandDispatcher::handle_command while preserving registered slash commands.
    if let Some(stripped) = input.strip_prefix('/') {
        let token = input.split_whitespace().next().unwrap_or("");
        let stripped_token = stripped.split_whitespace().next().unwrap_or("");
        if !registered(token) && (registered(stripped_token) || !token.starts_with("//")) {
            return stripped;
        }
    }
    input
}

#[cfg(test)]
mod tests {
    #[test]
    fn filters_the_name_pumpkin_will_dispatch() {
        let registered = |name: &str| matches!(name, "worldspawn" | "/set");
        assert_eq!(
            super::dispatch_input("/worldspawn true", registered),
            "worldspawn true"
        );
        assert_eq!(super::dispatch_input("/set", registered), "/set");
        assert_eq!(super::dispatch_input("//set", registered), "/set");
        assert_eq!(super::dispatch_input("//unknown", registered), "//unknown");
    }
}

//! MidnightLib 1.10.0, which the host provides natively for the pinned JAR and the pinned mods
//! that use it: each `MidnightConfig` class's `config/<modid>.json`, which it reads as Gson does
//! and writes when that fails, and the `/midnightconfig` command of its `AutoCommand`. Its
//! other code is the client's config screens.

use super::aot_plugins::{PilotLoader, metadata};
use pumpkin_core::{
    command::{
        argument_builder::{ArgumentBuilder, argument, command, literal},
        argument_types::core::{bool::BoolArgumentType, string::StringArgumentType},
        context::{command_context::CommandContext, command_source::CommandSource},
        node::{
            CommandExecutor, CommandExecutorResult, Requirement, detached::CommandDetachedNode,
        },
    },
    plugin::api::{Context, Plugin, PluginFuture},
};
use pumpkin_hybrid_compat::aot::midnight_config::{self, Config, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, PoisonError},
};

/// The pinned mods' config classes, by the role of their JAR.
const CLASSES: [(&str, &str); 1] = [(
    "repurposed_structures",
    "com/telepathicgrunt/repurposedstructures/configs/RSModdedLootConfig",
)];

/// The MidnightLib JAR and the configs, in the order the mods registered them.
static STATE: OnceLock<(PathBuf, Mutex<Vec<Config>>)> = OnceLock::new();

/// The mods' `MidnightConfig.init`, from their initializers: each config read or written.
pub(super) fn install_from_mods() -> pumpkin_hybrid_compat::Result<()> {
    let folder = std::env::current_dir()?.join("mods");
    let Ok(entries) = fs::read_dir(&folder) else {
        return Ok(());
    };
    let mut pinned = std::collections::BTreeMap::new();
    for entry in entries {
        let path = entry?.path();
        if path.extension().is_none_or(|extension| extension != "jar") {
            continue;
        }
        let hash = pumpkin_hybrid_compat::checksum::digest(fs::File::open(&path)?)?;
        if let Some(role) = pumpkin_hybrid_compat::worldgen::host_runtime(&hash) {
            pinned.insert(role, path);
        }
    }
    let users: Vec<_> = CLASSES
        .iter()
        .filter_map(|(role, class)| Some((pinned.get(role)?, *class)))
        .collect();
    if users.is_empty() {
        return Ok(());
    }
    let jar = pinned
        .get("midnightlib")
        .ok_or("un mod fijado usa MidnightLib, que no está fijada")?;
    let mut configs = Vec::new();
    for (mod_jar, class) in users {
        let mut config = midnight_config::read(mod_jar, class)
            .map_err(|error| format!("{}: {error}", mod_jar.display()))?;
        load(&mut config)?;
        configs.push(config);
    }
    STATE
        .set((jar.clone(), Mutex::new(configs)))
        .map_err(|_| "MidnightLib ya está instalada")?;
    Ok(())
}

fn path(modid: &str) -> PathBuf {
    Path::new("config").join(format!("{modid}.json"))
}

/// `loadValuesFromJson`: Gson's `fromJson` into the class's fields, which on any failure writes
/// the file with the values it has. An empty file reads as nothing.
// shortcut: strict JSON, where Gson's reader also takes some lenient syntax; upgrade if a pinned
// mod's users edit the file by hand.
fn load(config: &mut Config) -> pumpkin_hybrid_compat::Result<()> {
    let file = path(&config.modid);
    let applied = fs::read_to_string(&file).map_err(drop).and_then(|text| {
        if text.trim().is_empty() {
            return Ok(());
        }
        let json: serde_json::Value = serde_json::from_str(&text).map_err(drop)?;
        let object = json.as_object().ok_or(())?;
        for (name, value) in object {
            let Some((_, field)) = config.entries.iter_mut().find(|(field, _)| field == name)
            else {
                continue;
            };
            match (&*field, value) {
                (_, serde_json::Value::Null) => {}
                (Value::Boolean(_), serde_json::Value::Bool(bit)) => *field = Value::Boolean(*bit),
                // Gson's boolean adapter takes a string as `Boolean.parseBoolean` does.
                (Value::Boolean(_), serde_json::Value::String(text)) => {
                    *field = Value::Boolean(text.eq_ignore_ascii_case("true"));
                }
                (Value::Text(_), serde_json::Value::String(text)) => {
                    *field = Value::Text(text.clone());
                }
                (Value::Text(_), serde_json::Value::Bool(bit)) => {
                    *field = Value::Text(bit.to_string());
                }
                (Value::Text(_), serde_json::Value::Number(number)) => {
                    *field = Value::Text(number.to_string());
                }
                _ => return Err(()),
            }
        }
        Ok(())
    });
    if applied.is_err() {
        write(config)?;
    }
    Ok(())
}

fn write(config: &Config) -> pumpkin_hybrid_compat::Result<()> {
    fs::create_dir_all("config")?;
    fs::write(path(&config.modid), midnight_config::write(&config.entries))?;
    Ok(())
}

/// The plugin that registers `/midnightconfig`, when a pinned mod has a config.
pub(super) fn loader() -> Option<PilotLoader> {
    let (jar, _) = STATE.get()?;
    Some(PilotLoader::new(
        jar.clone(),
        Vec::new(),
        Arc::new(AutoCommand),
        metadata("MidnightLib", "1.10.0", "Lightweight config library with config screens and commands."),
    ))
}

struct AutoCommand;

impl Plugin for AutoCommand {
    fn on_load(&self, context: Arc<Context>) -> PluginFuture<'_, std::result::Result<(), String>> {
        Box::pin(async move {
            let node = command_node();
            let dispatchers = &context.server.command_dispatcher;
            if dispatchers.load().has_command("midnightconfig") {
                return Err("El comando /midnightconfig ya está registrado".to_owned());
            }
            dispatchers.rcu(|dispatcher| {
                let mut dispatcher = (**dispatcher).clone();
                dispatcher.register(node.clone());
                Arc::new(dispatcher)
            });
            context.reload_commands_for_everyone();
            Ok(())
        })
    }
}

/// `/midnightconfig <modid> <field> [value]`, which `AutoCommand` builds from each entry.
fn command_node() -> CommandDetachedNode {
    let mut root = command("midnightconfig", "").requires(Requirement(Arc::new(gamemaster)));
    let configs = STATE.get().map(|(_, configs)| {
        configs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|config| {
                let fields: Vec<(String, bool)> = config
                    .entries
                    .iter()
                    .map(|(name, value)| (name.clone(), matches!(value, Value::Boolean(_))))
                    .collect();
                (config.modid.clone(), fields)
            })
            .collect::<Vec<_>>()
    });
    for (modid, fields) in configs.unwrap_or_default() {
        let mut node = literal(modid.clone());
        for (field, boolean) in fields {
            let value = if boolean {
                argument("value", BoolArgumentType)
            } else {
                argument("value", StringArgumentType::QuotablePhrase)
            };
            node = node.then(
                literal(field.clone())
                    .executes(Get(modid.clone(), field.clone()))
                    .then(value.executes(Set(modid.clone(), field, boolean))),
            );
        }
        root = root.then(node);
    }
    root.into()
}

/// `PermissionLevel.GAMEMASTERS`.
fn gamemaster(source: &CommandSource) -> bool {
    source
        .player_or_none()
        .is_none_or(|player| player.permission_lvl.load() as u8 >= 2)
}

fn with_entry<T>(modid: &str, field: &str, run: impl FnOnce(&mut Config, usize) -> T) -> Option<T> {
    let (_, configs) = STATE.get()?;
    let mut configs = configs.lock().unwrap_or_else(PoisonError::into_inner);
    let config = configs.iter_mut().find(|config| config.modid == modid)?;
    let index = config.entries.iter().position(|(name, _)| name == field)?;
    Some(run(config, index))
}

fn text(value: &Value) -> String {
    match value {
        Value::Boolean(bit) => bit.to_string(),
        Value::Int(number) => number.to_string(),
        Value::Text(text) => text.clone(),
    }
}

struct Get(String, String);

impl CommandExecutor for Get {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        if let Some(value) = with_entry(&self.0, &self.1, |config, index| text(&config.entries[index].1)) {
            context.source.send_feedback(
                pumpkin_util::text::TextComponent::text(format!("The value of {} is {value}", self.1)),
                true,
            );
        }
        Ok(0)
    }
}

struct Set(String, String, bool);

impl CommandExecutor for Set {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let value = if self.2 {
            Value::Boolean(BoolArgumentType::get(context, "value")?)
        } else {
            Value::Text(StringArgumentType::get(context, "value")?.to_owned())
        };
        let shown = text(&value);
        let written = with_entry(&self.0, &self.1, |config, index| {
            config.entries[index].1 = value;
            write(config)
        });
        match written {
            Some(Ok(())) => {
                context.source.send_feedback(
                    pumpkin_util::text::TextComponent::text(format!(
                        "Successfully set {} to {shown}",
                        self.1
                    )),
                    true,
                );
                Ok(1)
            }
            // `writeChanges` only logs a failed write.
            Some(Err(error)) => {
                tracing::warn!("MidnightLib: {error}");
                Ok(1)
            }
            None => Ok(0),
        }
    }
}

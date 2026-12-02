//! Bukkit, Spigot and Paper plugins compiled whole, in their own module: the host serves the
//! platform's API on Pumpkin's objects. Each plugin is a Pumpkin plugin whose activation runs
//! the `JavaPlugin` constructor, `onLoad` and `onEnable` of its `main` class, and whose unload
//! runs `onDisable` and drops its commands and listeners, as Bukkit's plugin manager does.
//! The commands of its `plugin.yml` go on Pumpkin's dispatcher with their permission, usage and
//! permission message; their executor and completer are what the plugin set, or the plugin.
//! `hasPermission` follows the defaults of the plugins' `plugin.yml` and operator status.
//! `getConfig` is a `YamlConfiguration` of the plugin's folder with the JAR's `config.yml` as
//! its defaults.
//!
//! Threads: the plugin states sit behind `PLUGINS`, which no module call runs under; a call
//! copies what it needs out first. Module calls run one thread at a time (`GeneralModule`).

use crate::aot_plugins::{PilotLoader, metadata};
use super::{Object, add, argument, constant, reclaimable, warn};
use pumpkin_core::{
    command::{
        argument_builder::{ArgumentBuilder, argument as argument_node, command},
        argument_types::core::string::StringArgumentType,
        context::{command_context::CommandContext, command_source::CommandSource},
        node::{CommandExecutor, CommandExecutorResult, Requirement, detached::CommandDetachedNode},
        suggestion::{
            provider::{SuggestionProvider, SuggestionProviderResult},
            suggestions::SuggestionsBuilder,
        },
    },
    entity::{EntityBase, player::Player},
    plugin::{
        BoxFuture, EventHandler,
        api::{
            Context, Plugin, PluginFuture,
            events::{
                entity::entity_death::PlayerDeathEvent,
                player::{
                    player_chat::PlayerChatEvent, player_join::PlayerJoinEvent,
                    player_leave::PlayerLeaveEvent, player_move::PlayerMoveEvent, player_respawn::PlayerRespawnEvent,
                },
                server::server_tick_end::ServerTickEndEvent,
            },
        },
    },
    server::Server,
    world::World,
};
use pumpkin_hybrid_compat::aot::{
    BukkitYaml, PluginDescriptor, Subscriber,
    general_runtime::{
        GeneralModule, HostSlot, boolean, double, integer, object_array, read_double, read_integer, read_list,
        read_string, retain, string,
    },
};
use pumpkin_util::{math::vector3::Vector3, text::TextComponent};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, PoisonError},
};

/// A plugin's `FileConfiguration`: its tree, and the defaults `getConfig` reads from the JAR.
pub(super) struct ConfigDoc {
    tree: Mutex<BukkitYaml>,
    /// The comments of the file it was read from, which saving writes back.
    comments: Mutex<pumpkin_hybrid_compat::aot::YamlComments>,
    defaults: Mutex<Option<BukkitYaml>>,
    /// `options().header(text)`: comment lines saving writes first.
    header: Mutex<Option<String>>,
    /// `options().copyDefaults(true)`: saving writes the defaults too.
    copy_defaults: std::sync::atomic::AtomicBool,
}

impl ConfigDoc {
    fn new(tree: BukkitYaml, defaults: Option<BukkitYaml>) -> Arc<Self> {
        Arc::new(Self {
            tree: Mutex::new(tree),
            comments: Mutex::new(pumpkin_hybrid_compat::aot::YamlComments::default()),
            defaults: Mutex::new(defaults),
            header: Mutex::new(None),
            copy_defaults: std::sync::atomic::AtomicBool::new(false),
        })
    }

    /// What `saveToString` writes.
    fn dump(&self) -> String {
        let tree = self.tree.lock().unwrap_or_else(PoisonError::into_inner);
        let comments = self.comments.lock().unwrap_or_else(PoisonError::into_inner);
        let body = match &*self.defaults.lock().unwrap_or_else(PoisonError::into_inner) {
            Some(defaults) if self.copy_defaults.load(std::sync::atomic::Ordering::Relaxed) => {
                BukkitYaml::merged(defaults, &tree).dump_with(&comments)
            }
            _ => tree.dump_with(&comments),
        };
        // The header's lines as comments, then a blank line, as Bukkit writes them.
        match &*self.header.lock().unwrap_or_else(PoisonError::into_inner) {
            Some(header) if !header.is_empty() => {
                let lines: String = header.lines().map(|line| if line.is_empty() { "\n".to_owned() } else { format!("# {line}\n") }).collect();
                format!("{lines}\n{body}")
            }
            _ => body,
        }
    }
}

/// An element of a collection the platform returns.
#[derive(Clone)]
pub(super) enum Item {
    Text(String),
    Object(Object),
}

impl Item {
    fn word(&self) -> i64 {
        match self {
            Self::Text(text) => string(text),
            Self::Object(object) => add(object.clone()),
        }
    }
}

struct PluginState {
    descriptor: PluginDescriptor,
    jar: PathBuf,
    /// `plugins/<name>`, the data folder.
    folder: PathBuf,
    /// The fields of the `main` class's object, which the server keeps (`get.` and `set.`).
    fields: HashMap<String, i64>,
    config: Option<Arc<ConfigDoc>>,
    /// The executor and completer of each command of `plugin.yml`, by its index.
    executors: HashMap<usize, i64>,
    completers: HashMap<usize, i64>,
    enabled: bool,
}

struct Handler {
    plugin: usize,
    event: String,
    priority: usize,
    receive_canceled: bool,
    subscriber: usize,
    this: i64,
}

static MODULE: OnceLock<Arc<GeneralModule>> = OnceLock::new();
static PLUGINS: Mutex<Vec<PluginState>> = Mutex::new(Vec::new());
static SUBSCRIBERS: OnceLock<Vec<Subscriber>> = OnceLock::new();
static HANDLERS: Mutex<Vec<Handler>> = Mutex::new(Vec::new());
static SERVER: OnceLock<Arc<Server>> = OnceLock::new();
/// Permissions plugins add at run time (`PluginManager.addPermission`).
static ADDED: Mutex<Vec<pumpkin_hybrid_compat::aot::PermissionSpec>> = Mutex::new(Vec::new());

fn with<R>(index: usize, read: impl FnOnce(&mut PluginState) -> R) -> Option<R> {
    PLUGINS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_mut(index)
        .map(read)
}

/// Whether plugins run here.
pub(super) fn installed() -> bool {
    MODULE.get().is_some()
}

/// Compiles the plugins of `jars` as one module, in the order their dependencies give.
pub(crate) fn install(jars: &[PathBuf]) -> Result<(), String> {
    if jars.is_empty() {
        return Ok(());
    }
    let descriptors: Vec<PluginDescriptor> = jars
        .iter()
        .map(|jar| PluginDescriptor::read(jar).map_err(|error| error.to_string()))
        .collect::<Result<_, _>>()?;
    let order = pumpkin_hybrid_compat::aot::bukkit_load_order(&descriptors)
        .map_err(|error| error.to_string())?;
    let jars: Vec<PathBuf> = order.iter().map(|&at| jars[at].clone()).collect();
    let members: Vec<&Path> = jars.iter().map(PathBuf::as_path).collect();
    let (directory, _) = pumpkin_hybrid_compat::aot::general_cached_group(
        &members,
        Path::new(".aot-cache/general"),
        Some(pumpkin_hybrid_compat::aot::Fml::Bukkit),
    )
    .map_err(|error| format!("plugins Bukkit: {error}"))?;
    let module = GeneralModule::load(&directory, Box::new(dispatch))
        .map_err(|error| format!("plugins Bukkit: {error}"))?;
    let mut subscribers = Vec::new();
    for jar in &jars {
        subscribers.extend(
            pumpkin_hybrid_compat::aot::neoforge_subscribers(jar).map_err(|error| error.to_string())?,
        );
    }
    let _ = SUBSCRIBERS.set(subscribers);
    let mut plugins = PLUGINS.lock().unwrap_or_else(PoisonError::into_inner);
    for (&at, jar) in order.iter().zip(&jars) {
        let descriptor = descriptors[at].clone();
        let main = descriptor.main.replace('.', "/");
        if !module.has(&main, "<init>", "()V") && !module.has(&main, "onEnable", "()V") {
            return Err(format!("{}: {main} sin compilar", jar.display()));
        }
        plugins.push(PluginState {
            folder: PathBuf::from("plugins").join(&descriptor.name),
            descriptor,
            jar: jar.clone(),
            fields: HashMap::new(),
            config: None,
            executors: HashMap::new(),
            completers: HashMap::new(),
            enabled: false,
        });
    }
    drop(plugins);
    MODULE
        .set(Arc::new(module))
        .map_err(|_| "los plugins Bukkit ya están instalados")?;
    Ok(())
}

/// One Pumpkin plugin for each Bukkit plugin, in load order.
pub(crate) fn loaders() -> Vec<PilotLoader> {
    let plugins = PLUGINS.lock().unwrap_or_else(PoisonError::into_inner);
    plugins
        .iter()
        .enumerate()
        .map(|(index, plugin)| {
            let descriptor = &plugin.descriptor;
            PilotLoader::new(
                plugin.jar.clone(),
                Vec::new(),
                Arc::new(BukkitPlugin(index)),
                metadata(&descriptor.name, &descriptor.version, ""),
            )
        })
        .collect()
}

/// The plugin's object: one constant, as Java's single instance. Its word is the module's
/// wrapper of the handle, so it is made inside one of the module's calls or arenas.
fn plugin_word(index: usize) -> i64 {
    constant(Object::BukkitPlugin(index), |known| {
        matches!(known, Object::BukkitPlugin(other) if *other == index)
    })
}

/// Calls `name` on `this`, a plugin object or one of the module's: the method of its class,
/// or the only class that compiled it.
fn call_on(module: &GeneralModule, this: i64, name: &str, descriptor: &str, words: &[i64]) -> Option<(i32, i64)> {
    let class = match argument(this) {
        Some(Object::BukkitPlugin(index)) => with(index, |plugin| plugin.descriptor.main.replace('.', "/"))?,
        _ => module.class_of(this)?.0.to_owned(),
    };
    let owner = if module.has(&class, name, descriptor) {
        class
    } else {
        let exporters = module.exporters(name, descriptor);
        match exporters.as_slice() {
            [only] => only.clone(),
            _ => return None,
        }
    };
    let arguments: Vec<i64> = std::iter::once(this).chain(words.iter().copied()).collect();
    module.call(&owner, name, descriptor, &arguments).ok()
}

fn report(what: &str, outcome: Option<(i32, i64)>) -> bool {
    match outcome {
        Some((0, _)) => true,
        Some((status, thrown)) => {
            let class = MODULE
                .get()
                .and_then(|module| module.class_of(thrown).map(|(class, _)| class.to_owned()))
                .unwrap_or_else(|| "?".to_owned());
            warn(&format!("Bukkit {what}: estado {status} ({class})"));
            false
        }
        None => {
            warn(&format!("Bukkit {what}: sin compilar"));
            false
        }
    }
}

struct BukkitPlugin(usize);

impl Plugin for BukkitPlugin {
    fn on_load(&self, context: Arc<Context>) -> PluginFuture<'_, Result<(), String>> {
        Box::pin(async move {
            let _ = SERVER.set(context.server.clone());
            let index = self.0;
            let module = MODULE.get().ok_or("sin módulo de plugins Bukkit")?;
            let (name, main) = with(index, |plugin| {
                (plugin.descriptor.name.clone(), plugin.descriptor.main.replace('.', "/"))
            })
            .ok_or("plugin Bukkit desconocido")?;
            tracing::info!("[{name}] Loading {name}");
            // What the constructor and `onEnable` keep stays, as the plugin's own fields. The
            // plugin's word is made in the module's arena: its wrapper is this module's.
            let ran = module
                .in_permanent_arena(|| {
                    let this = plugin_word(index);
                    for method in ["<init>", "onLoad"] {
                        if module.has(&main, method, "()V")
                            && !report(&format!("{name}.{method}"), module.call(&main, method, "()V", &[this]).ok())
                        {
                            return false;
                        }
                    }
                    tracing::info!("[{name}] Enabling {name}");
                    with(index, |plugin| plugin.enabled = true);
                    !module.has(&main, "onEnable", "()V")
                        || report(&format!("{name}.onEnable"), module.call(&main, "onEnable", "()V", &[this]).ok())
                })
                .map_err(|error| error.to_string())?;
            if !ran {
                with(index, |plugin| plugin.enabled = false);
                return Err(format!("{name}: onEnable falló"));
            }
            register_permissions(&context, index);
            register_commands(&context, index)?;
            register_events_for(&context, index);
            Ok(())
        })
    }

    fn on_unload(&self, context: Arc<Context>) -> PluginFuture<'_, Result<(), String>> {
        Box::pin(async move {
            let index = self.0;
            let Some(module) = MODULE.get() else {
                return Ok(());
            };
            let (name, main, commands) = with(index, |plugin| {
                plugin.enabled = false;
                (
                    plugin.descriptor.name.clone(),
                    plugin.descriptor.main.replace('.', "/"),
                    plugin.descriptor.commands.clone(),
                )
            })
            .ok_or("plugin Bukkit desconocido")?;
            tracing::info!("[{name}] Disabling {name}");
            if module.has(&main, "onDisable", "()V") {
                let outcome = module
                    .in_permanent_arena(|| module.call(&main, "onDisable", "()V", &[plugin_word(index)]).ok())
                    .ok()
                    .flatten();
                report(&format!("{name}.onDisable"), outcome);
            }
            HANDLERS
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .retain(|handler| handler.plugin != index);
            // Pumpkin's plugin manager drops the commands of the plugin's source.
            let _ = commands;
            context.reload_commands_for_everyone();
            Ok(())
        })
    }
}

/// The plugin's commands on Pumpkin's dispatcher: each label alone and with its arguments as
/// one greedy string, which Bukkit splits on spaces.
fn register_commands(context: &Context, index: usize) -> Result<(), String> {
    let (name, commands) = with(index, |plugin| {
        (plugin.descriptor.name.clone(), plugin.descriptor.commands.clone())
    })
    .ok_or("plugin Bukkit desconocido")?;
    let mut nodes = Vec::new();
    for (at, spec) in commands.iter().enumerate() {
        for label in std::iter::once(&spec.name).chain(&spec.aliases) {
            let run = || BukkitCommand {
                plugin: index,
                command: at,
                label: label.clone(),
            };
            // Paper's Brigadier node requires the command's permission: without it a player
            // does not see the command.
            let permission = spec.permission.clone();
            let mut node: CommandDetachedNode = command(label.clone(), spec.description.clone())
                .requires(Requirement(Arc::new(move |source: &CommandSource| {
                    permission
                        .as_deref()
                        .is_none_or(|permission| permitted(source.executing_player(), permission))
                })))
                .executes(run())
                .then(
                    argument_node("args", StringArgumentType::GreedyPhrase)
                        .suggests(BukkitCompletions(run()))
                        .executes(run()),
                )
                .into();
            node.meta.source = Some(name.clone());
            nodes.push(node);
        }
    }
    let dispatchers = &context.server.command_dispatcher;
    dispatchers.rcu(|dispatcher| {
        let mut dispatcher = (**dispatcher).clone();
        for node in &nodes {
            dispatcher.register(node.clone());
        }
        Arc::new(dispatcher)
    });
    context.reload_commands_for_everyone();
    Ok(())
}

#[derive(Clone)]
struct BukkitCommand {
    plugin: usize,
    command: usize,
    label: String,
}

/// Who runs a command: a player, or the console.
fn sender(source: &CommandSource) -> i64 {
    match source.executing_player() {
        Some(player) => add(Object::Player(player)),
        None => console(),
    }
}

fn console() -> i64 {
    constant(Object::BukkitConsole, |known| matches!(known, Object::BukkitConsole))
}

fn command_word(plugin: usize, command: usize) -> i64 {
    constant(Object::BukkitCommand(plugin, command), |known| {
        matches!(known, Object::BukkitCommand(a, b) if (*a, *b) == (plugin, command))
    })
}

/// Paper's arguments: what follows the label, split on spaces with no empty ones
/// (`StringUtils.split`).
fn split_arguments(context: &CommandContext) -> Vec<String> {
    match StringArgumentType::get(context, "args") {
        Ok(text) => text.split(' ').filter(|part| !part.is_empty()).map(str::to_owned).collect(),
        _ => Vec::new(),
    }
}

const ON_COMMAND: &str = "(Lorg/bukkit/command/CommandSender;Lorg/bukkit/command/Command;Ljava/lang/String;[Ljava/lang/String;)Z";
const ON_TAB_COMPLETE: &str = "(Lorg/bukkit/command/CommandSender;Lorg/bukkit/command/Command;Ljava/lang/String;[Ljava/lang/String;)Ljava/util/List;";

impl CommandExecutor for BukkitCommand {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let Some(module) = MODULE.get() else {
            return Ok(0);
        };
        let Some((spec, executor, enabled)) = with(self.plugin, |plugin| {
            (
                plugin.descriptor.commands[self.command].clone(),
                plugin.executors.get(&self.command).copied(),
                plugin.enabled,
            )
        }) else {
            return Ok(0);
        };
        if !enabled {
            return Ok(0);
        }
        let source = context.source.as_ref();
        // `Command.testPermission`: the permission message, or Bukkit's, with `<permission>`.
        if let Some(permission) = &spec.permission
            && !permitted(source.executing_player(), permission)
        {
            let message = spec.permission_message.clone().unwrap_or_else(|| {
                "§cI'm sorry, but you do not have permission to perform this command. Please contact the server administrators if you believe that this is in error.".to_owned()
            });
            if !message.is_empty() {
                for line in message.replace("<permission>", permission).split('\n') {
                    tell(source, line);
                }
            }
            return Ok(1);
        }
        let arguments = split_arguments(context);
        let handled = reclaimable(module, || {
            super::together(|| {
                let words = [
                    sender(source),
                    command_word(self.plugin, self.command),
                    string(&self.label),
                    object_array(&arguments.iter().map(|text| string(text)).collect::<Vec<_>>()),
                ];
                let this = executor.unwrap_or_else(|| plugin_word(self.plugin));
                let outcome = call_on(module, this, "onCommand", ON_COMMAND, &words);
                report(&format!("/{}", self.label), outcome);
                Some(matches!(outcome, Some((0, 1))))
            })
        });
        // `false`: the usage, with `<command>` as the label.
        if matches!(handled, Ok(Some(false))) && !spec.usage.is_empty() {
            for line in spec.usage.replace("<command>", &self.label).split('\n') {
                tell(source, line);
            }
        }
        Ok(1)
    }
}

struct BukkitCompletions(BukkitCommand);

impl SuggestionProvider for BukkitCompletions {
    fn suggest(&self, context: &CommandContext, mut builder: SuggestionsBuilder) -> SuggestionProviderResult {
        let command = &self.0;
        let remaining = builder.remaining().to_owned();
        let Some(module) = MODULE.get() else {
            return builder.build();
        };
        let completer = with(command.plugin, |plugin| {
            plugin
                .completers
                .get(&command.command)
                .or_else(|| plugin.executors.get(&command.command))
                .copied()
        })
        .flatten();
        let arguments: Vec<String> = remaining.split(' ').map(str::to_owned).collect();
        let source = context.source.as_ref();
        let found = reclaimable(module, || {
            super::together(|| {
                let words = [
                    sender(source),
                    command_word(command.plugin, command.command),
                    string(&command.label),
                    object_array(&arguments.iter().map(|text| string(text)).collect::<Vec<_>>()),
                ];
                let this = completer.unwrap_or_else(|| plugin_word(command.plugin));
                match call_on(module, this, "onTabComplete", ON_TAB_COMPLETE, &words)? {
                    (0, 0) => Some(Vec::new()),
                    (0, list) => read_list(list)?.into_iter().map(read_string).collect(),
                    _ => None,
                }
            })
        });
        // Each completion replaces the last argument.
        let start = remaining.rfind(' ').map_or(0, |at| at + 1);
        let mut builder_at = builder.create_offset(builder.start + start);
        for text in found.ok().flatten().unwrap_or_default() {
            builder_at = builder_at.suggest(text);
        }
        builder = builder.append(builder_at);
        builder.build()
    }
}

/// A message to a command's source: a player's chat, or the console's log, from legacy text.
fn tell(source: &CommandSource, text: &str) {
    match source.player_or_none() {
        Some(player) => player.send_system_message(&TextComponent::from_legacy_string(text)),
        None => tracing::info!("{}", strip_codes(text)),
    }
}

fn strip_codes(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '§' {
            chars.next();
        } else {
            out.push(c);
        }
    }
    out
}

/// `hasPermission`: the console has every permission; a player has what the plugins'
/// `plugin.yml` grant by default (operators what is `op`), through a parent's children too,
/// and an undeclared permission only as an operator.
fn permitted(player: Option<Arc<Player>>, permission: &str) -> bool {
    let Some(player) = player else {
        return true;
    };
    let op = player.permission_lvl.load() as u8 > 0;
    let lower = permission.to_lowercase();
    // A permission a plugin declares is in Pumpkin's registry under the plugin's namespace:
    // Pumpkin decides, with what it grants the player and its permission event.
    let registered = {
        let plugins = PLUGINS.lock().unwrap_or_else(PoisonError::into_inner);
        plugins.iter().find_map(|plugin| {
            plugin
                .descriptor
                .permissions
                .iter()
                .find(|spec| spec.name.to_lowercase() == lower && spec.default != pumpkin_hybrid_compat::aot::PermissionDefault::NotOp)
                .map(|_| pumpkin_node(&plugin.descriptor.name, &lower))
        })
    };
    if let (Some(node), Some(server)) = (registered, SERVER.get())
        && player.has_permission(server, &node)
    {
        return true;
    }
    let plugins = PLUGINS.lock().unwrap_or_else(PoisonError::into_inner);
    let added = ADDED.lock().unwrap_or_else(PoisonError::into_inner);
    let declared: Vec<_> = plugins
        .iter()
        .flat_map(|plugin| plugin.descriptor.permissions.iter())
        .chain(added.iter())
        .collect();
    if let Some(spec) = declared.iter().find(|spec| spec.name.to_lowercase() == lower) {
        // `not op`, which Pumpkin's defaults lack, and those added at run time.
        if spec.default == pumpkin_hybrid_compat::aot::PermissionDefault::NotOp && spec.default.grants(op)
            || added.iter().any(|known| known.name.to_lowercase() == lower) && spec.default.grants(op)
        {
            return true;
        }
    } else if op {
        return true;
    }
    // A parent the player has sets its children, which Pumpkin's registry does not expand.
    declared.iter().any(|parent| {
        parent.default.grants(op)
            && parent
                .children
                .iter()
                .any(|(child, value)| child.to_lowercase() == lower && *value)
    })
}

/// A plugin's permission as Pumpkin's registry keeps it: `<plugin>:<node>`.
fn pumpkin_node(plugin: &str, node: &str) -> String {
    format!("{plugin}:{}", node.to_lowercase())
}

/// The permissions of the plugin's `plugin.yml` in Pumpkin's registry, with their defaults
/// (`op` as any operator level) and children; `not op` stays the bridge's.
fn register_permissions(context: &Context, index: usize) {
    use pumpkin_hybrid_compat::aot::PermissionDefault as Bukkit;
    use pumpkin_util::{PermissionLvl, permission::{Permission, PermissionDefault}};
    let Some((name, specs)) = with(index, |plugin| (plugin.descriptor.name.clone(), plugin.descriptor.permissions.clone())) else {
        return;
    };
    for spec in specs {
        let default = match spec.default {
            Bukkit::True => PermissionDefault::Allow,
            Bukkit::False | Bukkit::NotOp => PermissionDefault::Deny,
            Bukkit::Op => PermissionDefault::Op(PermissionLvl::One),
        };
        let permission = Permission {
            node: pumpkin_node(&name, &spec.name),
            description: String::new(),
            default,
            children: spec.children.iter().map(|(child, value)| (pumpkin_node(&name, child), *value)).collect(),
        };
        if let Err(error) = context.register_permission(permission) {
            warn(&format!("Bukkit {name}: permiso {}: {error}", spec.name));
        }
    }
}

/// `ChatColor.translateAlternateColorCodes`.
fn translate_codes(code: char, text: &str) -> String {
    const CODES: &str = "0123456789AaBbCcDdEeFfKkLlMmNnOoRrXx";
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while at < chars.len() {
        if chars[at] == code && chars.get(at + 1).is_some_and(|next| CODES.contains(*next)) {
            out.push('§');
            out.push(chars[at + 1].to_ascii_lowercase());
            at += 2;
        } else {
            out.push(chars[at]);
            at += 1;
        }
    }
    out
}

/// Bukkit's name of a level: its folder's, `world`, `world_nether` or `world_the_end`.
fn world_name(world: &World) -> String {
    match world.dimension.minecraft_name {
        "minecraft:overworld" => "world".to_owned(),
        "minecraft:the_nether" => "world_nether".to_owned(),
        "minecraft:the_end" => "world_the_end".to_owned(),
        other => other.replace(':', "_"),
    }
}

fn world_named(name: &str) -> Option<Arc<World>> {
    SERVER
        .get()?
        .worlds
        .load()
        .iter()
        .find(|world| world_name(world) == name)
        .cloned()
}

fn read_float(word: i64) -> f32 {
    f32::from_bits(word as u32)
}

fn float_word(value: f32) -> i64 {
    i64::from(value.to_bits())
}

fn double_word(value: f64) -> i64 {
    value.to_bits() as i64
}

/// A configuration value as the module's object: a string, a boxed number, a list or a
/// section of the same document.
fn yaml_word(doc: &Arc<ConfigDoc>, path: &str, value: &BukkitYaml) -> i64 {
    match value {
        BukkitYaml::Null => 0,
        BukkitYaml::Str(text) => string(text),
        BukkitYaml::Int(value) => i32::try_from(*value).map_or_else(|_| double(*value as f64).unwrap_or(0), integer),
        BukkitYaml::Float(value) => double(*value).unwrap_or(0),
        BukkitYaml::Bool(value) => boolean(*value).unwrap_or(0),
        BukkitYaml::List(items) => {
            let Some(list) = pumpkin_hybrid_compat::aot::general_runtime::array_list() else {
                return 0;
            };
            for item in items {
                let _ = pumpkin_hybrid_compat::aot::general_runtime::list_push(list, yaml_word(doc, path, item));
            }
            list
        }
        BukkitYaml::Section(_) => add(Object::BukkitConfig(doc.clone(), Arc::from(path))),
    }
}

/// A module's value as YAML: strings, boxed numbers and booleans, lists, and `null`.
fn word_yaml(word: i64) -> Option<BukkitYaml> {
    if word == 0 {
        return None;
    }
    if let Some(text) = read_string(word) {
        return Some(BukkitYaml::Str(text));
    }
    if let Some(value) = read_integer(word) {
        return Some(BukkitYaml::Int(value.into()));
    }
    // The module's two `Boolean`s.
    for value in [false, true] {
        if boolean(value) == Some(word) {
            return Some(BukkitYaml::Bool(value));
        }
    }
    if let Some(value) = read_double(word) {
        return Some(BukkitYaml::Float(value));
    }
    // A `Float` is written as Java's `Float.toString`, which its `f64` gives for these values.
    if let Some(value) = pumpkin_hybrid_compat::aot::general_runtime::read_float(word) {
        return Some(BukkitYaml::Float(value.to_string().parse().unwrap_or(f64::from(value))));
    }
    if let Some(items) = read_list(word) {
        return Some(BukkitYaml::List(items.into_iter().filter_map(word_yaml).collect()));
    }
    match argument(word) {
        Some(Object::BukkitConfig(doc, path)) => {
            let tree = doc.tree.lock().unwrap_or_else(PoisonError::into_inner);
            tree.get(&path).cloned()
        }
        _ => None,
    }
}

fn full_path(base: &str, path: &str) -> String {
    if base.is_empty() {
        path.to_owned()
    } else if path.is_empty() {
        base.to_owned()
    } else {
        format!("{base}.{path}")
    }
}

/// The value at `path`, or the default's when the configuration has none.
fn lookup(doc: &ConfigDoc, path: &str, defaults: bool) -> Option<BukkitYaml> {
    let tree = doc.tree.lock().unwrap_or_else(PoisonError::into_inner);
    tree.get(path).cloned().or_else(|| {
        defaults
            .then(|| doc.defaults.lock().unwrap_or_else(PoisonError::into_inner).as_ref()?.get(path).cloned())
            .flatten()
    })
}

fn read_jar_entry(jar: &Path, name: &str) -> Option<Vec<u8>> {
    pumpkin_hybrid_compat::aot::plugin_resource(jar, name)
}

fn load_doc(file: &Path, defaults: Option<BukkitYaml>) -> Arc<ConfigDoc> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let tree = match BukkitYaml::parse(&text) {
        Ok(tree) => tree,
        Err(error) => {
            warn(&format!("Bukkit: {}: {error}", file.display()));
            BukkitYaml::Section(Vec::new())
        }
    };
    let doc = ConfigDoc::new(tree, defaults);
    *doc.comments.lock().unwrap_or_else(PoisonError::into_inner) = pumpkin_hybrid_compat::aot::YamlComments::parse(&text);
    doc
}

/// `getConfig()`: loaded once, from the data folder, over the JAR's `config.yml`.
fn plugin_config(index: usize) -> Option<Arc<ConfigDoc>> {
    if let Some(doc) = with(index, |plugin| plugin.config.clone()).flatten() {
        return Some(doc);
    }
    reload_config(index)
}

fn reload_config(index: usize) -> Option<Arc<ConfigDoc>> {
    let (jar, folder) = with(index, |plugin| (plugin.jar.clone(), plugin.folder.clone()))?;
    let defaults = read_jar_entry(&jar, "config.yml")
        .and_then(|bytes| BukkitYaml::parse(&String::from_utf8_lossy(&bytes)).ok());
    let doc = load_doc(&folder.join("config.yml"), defaults);
    with(index, |plugin| plugin.config = Some(doc.clone()));
    Some(doc)
}

/// `saveResource(path, replace)`: the JAR's file into the data folder.
fn save_resource(index: usize, name: &str, replace: bool) -> Option<()> {
    let (jar, folder) = with(index, |plugin| (plugin.jar.clone(), plugin.folder.clone()))?;
    let target = folder.join(name);
    if target.exists() && !replace {
        return Some(());
    }
    let bytes = read_jar_entry(&jar, name)?;
    std::fs::create_dir_all(target.parent()?).ok()?;
    std::fs::write(target, bytes).ok()
}

/// The module's dispatch: the platform's slots, then the server's.
fn dispatch(slot: &HostSlot, receiver: Option<u64>, arguments: &[i64]) -> Option<i64> {
    static REPORTED: Mutex<Vec<HostSlot>> = Mutex::new(Vec::new());
    if let Some(answer) = serve(slot, super::get(receiver), arguments) {
        if answer.is_none() {
            let mut reported = REPORTED.lock().unwrap_or_else(PoisonError::into_inner);
            if !reported.contains(slot) {
                warn(&format!("Bukkit: sin servir {}.{}{}", slot.class, slot.name, slot.descriptor));
                reported.push(slot.clone());
            }
        }
        return answer;
    }
    super::serve(slot, receiver, arguments)
}

fn player_of(this: &Option<Object>) -> Option<Arc<Player>> {
    match this {
        Some(Object::Player(player)) => Some(player.clone()),
        _ => None,
    }
}

fn location(player: &Player) -> Object {
    let entity = player.get_entity();
    let position = entity.pos.load();
    Object::BukkitLocation(
        Some(player.world()),
        position.x,
        position.y,
        position.z,
        entity.yaw.load(),
        entity.pitch.load(),
    )
}

/// The Bukkit API's slots, by the simple name of the class that declares them and the
/// method; `None` for one that is not the platform's.
#[allow(clippy::too_many_lines)]
fn serve(slot: &HostSlot, this: Option<Object>, arguments: &[i64]) -> Option<Option<i64>> {
    let full = slot.class.as_str();
    let class = full.rsplit('/').next().unwrap_or_default();
    let name = slot.name.as_str();
    let descriptor = slot.descriptor.as_str();
    let arg = |at: usize| arguments.get(at).copied().unwrap_or_default();
    // The plugin's own object: the methods it inherits from `JavaPlugin` and its fields.
    if let Some(Object::BukkitPlugin(index)) = this {
        let answer = match name {
            "pumpkin$super" => Some(0),
            field if field.starts_with("get.") => with(index, |plugin| {
                plugin.fields.get(&field[4..]).copied().unwrap_or_default()
            }),
            field if field.starts_with("set.") => {
                if descriptor.starts_with("(L") || descriptor.starts_with("([") {
                    retain();
                }
                with(index, |plugin| plugin.fields.insert(field[4..].to_owned(), arg(0)));
                Some(0)
            }
            "getConfig" => plugin_config(index).map(|doc| add(Object::BukkitConfig(doc, Arc::from("")))),
            "reloadConfig" => reload_config(index).map(|_| 0),
            "saveConfig" => {
                let doc = plugin_config(index)?;
                let folder = with(index, |plugin| plugin.folder.clone())?;
                let text = doc.dump();
                let _ = std::fs::create_dir_all(&folder);
                if let Err(error) = std::fs::write(folder.join("config.yml"), text) {
                    warn(&format!("Bukkit: config.yml: {error}"));
                }
                Some(0)
            }
            "saveDefaultConfig" => {
                save_resource(index, "config.yml", false);
                Some(0)
            }
            "saveResource" => {
                save_resource(index, &read_string(arg(0))?, arg(1) != 0);
                Some(0)
            }
            "getDataFolder" => with(index, |plugin| add(Object::Path(plugin.folder.clone()))),
            "getLogger" => Some(constant(Object::BukkitLogger(index), |known| {
                matches!(known, Object::BukkitLogger(other) if *other == index)
            })),
            "getName" => with(index, |plugin| string(&plugin.descriptor.name)),
            "getDescription" | "getPluginMeta" => Some(constant(Object::BukkitDescription(index), |known| {
                matches!(known, Object::BukkitDescription(other) if *other == index)
            })),
            "getServer" => Some(server_word()),
            "isEnabled" => with(index, |plugin| i64::from(plugin.enabled)),
            "getCommand" => {
                let wanted = read_string(arg(0))?.to_lowercase();
                with(index, |plugin| {
                    plugin
                        .descriptor
                        .commands
                        .iter()
                        .position(|spec| {
                            spec.name.to_lowercase() == wanted
                                || spec.aliases.iter().any(|alias| alias.to_lowercase() == wanted)
                        })
                        .map_or(0, |at| command_word(index, at))
                })
            }
            "instanceof" | "instanceof.hosted" => Some(i64::from(matches!(class, "JavaPlugin" | "Plugin" | "PluginBase" | "CommandExecutor" | "TabCompleter" | "TabExecutor" | "Listener") || full == with(index, |plugin| plugin.descriptor.main.replace('.', "/"))?)),
            _ => None,
        };
        if answer.is_some() {
            return Some(answer);
        }
    }
    if let Some(answer) = super::adventure::serve(full, class, name, descriptor, this.as_ref(), arguments) {
        return Some(answer);
    }
    if !(pumpkin_hybrid_compat::aot::BUKKIT_PLATFORM.iter().any(|prefix| full.starts_with(prefix))
        || full.starts_with("java/util/logging/")
        || matches!(this, Some(Object::BukkitLocation(..) | Object::BukkitConfig(..) | Object::BukkitCommand(..) | Object::BukkitConsole | Object::BukkitLogger(_) | Object::BukkitServer | Object::BukkitManager | Object::BukkitCollection(_) | Object::BukkitIterator(_) | Object::BukkitEvent(_) | Object::BukkitScheduler | Object::BukkitTask(_) | Object::BukkitOptions(_) | Object::BukkitFuture(_) | Object::BukkitEnvironment(_) | Object::BukkitDescription(_) | Object::BukkitPermission(_) | Object::BukkitPermissionDefault(_))))
    {
        // `new File(parent, child)`, which the server's own slots do not take.
        if (class, name) == ("File", "<init>") && descriptor == "(Ljava/io/File;Ljava/lang/String;)Ljava/io/File;" {
            let Some(Object::Path(parent)) = argument(arg(0)) else {
                return Some(None);
            };
            return Some(Some(add(Object::Path(parent.join(read_string(arg(1))?)))));
        }
        return None;
    }
    // The collections the platform returns, and their iterators.
    if let Some(Object::BukkitCollection(items)) = &this {
        return Some(match name {
            "iterator" => Some(add(Object::BukkitIterator(std::rc::Rc::new(std::cell::RefCell::new((items.clone(), 0)))))),
            "size" => Some(items.len() as i64),
            "get" if descriptor.starts_with("(I)") => Some(items.get(usize::try_from(arg(0)).ok()?)?.word()),
            "isEmpty" => Some(i64::from(items.is_empty())),
            "contains" => {
                let wanted = read_string(arg(0));
                Some(i64::from(items.iter().any(|item| matches!((item, &wanted), (Item::Text(text), Some(other)) if text == other))))
            }
            "instanceof" => Some(i64::from(matches!(class, "Set" | "Collection" | "Iterable" | "List"))),
            _ => None,
        });
    }
    if let Some(Object::BukkitIterator(at)) = &this {
        return Some(match name {
            "hasNext" => {
                let (items, next) = &*at.borrow();
                Some(i64::from(*next < items.len()))
            }
            "next" => {
                let mut at = at.borrow_mut();
                // shortcut: past the end is refused, not Java's `NoSuchElementException`.
                let item = at.0.get(at.1)?.clone();
                at.1 += 1;
                Some(item.word())
            }
            _ => None,
        });
    }
    if let Some(Object::BukkitEvent(posted)) = &this {
        return Some(event_call(posted, class, name, descriptor, arguments));
    }
    let answer = match (class, name) {
        ("Bukkit" | "Server", "getScheduler") => Some(constant(Object::BukkitScheduler, |known| matches!(known, Object::BukkitScheduler))),
        ("BukkitScheduler", _) => schedule(name, descriptor, arguments),
        ("BukkitTask", "getTaskId") => match this? {
            Object::BukkitTask(id) => Some(id as i64),
            _ => None,
        },
        ("BukkitTask", "cancel") => match this? {
            Object::BukkitTask(id) => {
                TASKS.lock().unwrap_or_else(PoisonError::into_inner).retain(|task| task.id != id);
                Some(0)
            }
            _ => None,
        },
        ("BukkitTask", "isCancelled") => match this? {
            Object::BukkitTask(id) => Some(i64::from(!TASKS.lock().unwrap_or_else(PoisonError::into_inner).iter().any(|task| task.id == id))),
            _ => None,
        },
        ("Bukkit" | "Server", "getOnlinePlayers") => {
            let players: Vec<Item> = SERVER
                .get()
                .map(|server| server.get_all_players().into_iter().map(|player| Item::Object(Object::Player(player))).collect())
                .unwrap_or_default();
            Some(add(Object::BukkitCollection(std::rc::Rc::new(players))))
        }
        ("Bukkit" | "Server", "getPlayer" | "getPlayerExact") if descriptor.starts_with("(Ljava/lang/String;)") => {
            let wanted = read_string(arg(0))?.to_lowercase();
            let found = SERVER.get().and_then(|server| {
                server.get_all_players().into_iter().find(|player| player.gameprofile.name.to_lowercase() == wanted)
            });
            Some(found.map_or(0, |player| add(Object::Player(player))))
        }
        ("Bukkit" | "Server", "broadcastMessage") => {
            let text = read_string(arg(0))?;
            if let Some(server) = SERVER.get() {
                for player in server.get_all_players() {
                    player.send_system_message(&TextComponent::from_legacy_string(&text));
                }
            }
            tracing::info!("{}", strip_codes(&text));
            Some(0)
        }
        ("PluginManager" | "Bukkit" | "Server", "isPluginEnabled") => {
            let wanted = read_string(arg(0))?.to_lowercase();
            let plugins = PLUGINS.lock().unwrap_or_else(PoisonError::into_inner);
            Some(i64::from(plugins.iter().any(|plugin| plugin.enabled && plugin.descriptor.name.to_lowercase() == wanted)))
        }
        ("PluginManager", "getPermission") => {
            let wanted = read_string(arg(0))?.to_lowercase();
            let plugins = PLUGINS.lock().unwrap_or_else(PoisonError::into_inner);
            let added = ADDED.lock().unwrap_or_else(PoisonError::into_inner);
            let found = plugins
                .iter()
                .flat_map(|plugin| plugin.descriptor.permissions.iter())
                .chain(added.iter())
                .find(|spec| spec.name.to_lowercase() == wanted)
                .cloned();
            drop((plugins, added));
            Some(found.map_or(0, |spec| add(Object::BukkitPermission(Arc::new(spec)))))
        }
        ("PluginManager", "addPermission") => {
            let Some(Object::BukkitPermission(spec)) = argument(arg(0)) else { return Some(None) };
            let mut added = ADDED.lock().unwrap_or_else(PoisonError::into_inner);
            // Bukkit refuses a permission that is already there.
            if added.iter().any(|known| known.name.eq_ignore_ascii_case(&spec.name)) {
                return Some(None);
            }
            added.push((*spec).clone());
            Some(0)
        }
        ("PermissionDefault", field) if field.starts_with("static.") => {
            let default = match &field[7..] {
                "TRUE" => pumpkin_hybrid_compat::aot::PermissionDefault::True,
                "FALSE" => pumpkin_hybrid_compat::aot::PermissionDefault::False,
                "OP" => pumpkin_hybrid_compat::aot::PermissionDefault::Op,
                "NOT_OP" => pumpkin_hybrid_compat::aot::PermissionDefault::NotOp,
                _ => return Some(None),
            };
            Some(constant(Object::BukkitPermissionDefault(default), |known| {
                matches!(known, Object::BukkitPermissionDefault(other) if *other == default)
            }))
        }
        ("Permission", "<init>") => {
            let name = read_string(arg(0))?;
            // `(name)`, `(name, description)`, `(name, default)`, `(name, description, default)`.
            let default = arguments[1..]
                .iter()
                .find_map(|&word| match argument(word) {
                    Some(Object::BukkitPermissionDefault(default)) => Some(default),
                    _ => None,
                })
                .unwrap_or(pumpkin_hybrid_compat::aot::PermissionDefault::Op);
            Some(add(Object::BukkitPermission(Arc::new(pumpkin_hybrid_compat::aot::PermissionSpec {
                name,
                default,
                children: Vec::new(),
            }))))
        }
        ("Permission", "getName") => match this? {
            Object::BukkitPermission(spec) => Some(string(&spec.name)),
            _ => None,
        },
        ("Bukkit" | "Server", "getName") => Some(string("Paper")),
        ("Bukkit" | "Server", "getVersion") => Some(string("26.3-205-pumpkin (MC: 26.3)")),
        ("Bukkit" | "Server", "getBukkitVersion") => Some(string("26.3-R0.1-SNAPSHOT")),
        ("Bukkit" | "Server", "getOnlineMode") => Some(i64::from(SERVER.get().is_some_and(|server| server.advanced_config.networking.java.online_mode))),
        ("PluginManager", "getPlugin") => {
            let wanted = read_string(arg(0))?.to_lowercase();
            let found = PLUGINS
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .iter()
                .position(|plugin| plugin.descriptor.name.to_lowercase() == wanted);
            Some(found.map_or(0, plugin_word))
        }
        ("ChatColor", "translateAlternateColorCodes") => {
            let code = char::from_u32(arg(0) as u32)?;
            Some(string(&translate_codes(code, &read_string(arg(1))?)))
        }
        ("Bukkit", "getServer") => Some(server_word()),
        // `JavaPlugin.getPlugin(C.class)`, which the compiler gives the class's name.
        ("JavaPlugin", "pumpkin$plugin") => {
            let main = read_string(arg(0))?;
            let found = PLUGINS
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .iter()
                .position(|plugin| plugin.descriptor.main.replace('.', "/") == main);
            Some(found.map_or(0, plugin_word))
        }
        ("Bukkit" | "Server", "getWorld") if descriptor.starts_with("(Ljava/lang/String;)") => {
            Some(world_named(&read_string(arg(0))?).map_or(0, |world| add(Object::World(world))))
        }
        ("Bukkit" | "Server", "getPluginManager") => Some(constant(Object::BukkitManager, |known| {
            matches!(known, Object::BukkitManager)
        })),
        ("Bukkit" | "Server", "getConsoleSender") => Some(console()),
        ("PluginManager", "registerEvents") => {
            retain();
            register_events(arg(0), arg(1));
            Some(0)
        }
        ("Logger", "info" | "warning" | "severe" | "fine") => {
            let Some(Object::BukkitLogger(index)) = this else {
                return Some(None);
            };
            let plugin = with(index, |plugin| plugin.descriptor.name.clone())?;
            let message = read_string(arg(0)).unwrap_or_else(|| "null".to_owned());
            match name {
                "severe" => tracing::error!("[{plugin}] {message}"),
                "warning" => tracing::warn!("[{plugin}] {message}"),
                _ => tracing::info!("[{plugin}] {message}"),
            }
            Some(0)
        }
        // A command's sender: a player or the console.
        ("CommandSender" | "Player" | "HumanEntity" | "Entity" | "ConsoleCommandSender" | "Permissible" | "ServerOperator", _)
            if matches!(this, Some(Object::Player(_) | Object::BukkitConsole)) =>
        {
            let player = player_of(&this);
            match name {
                "instanceof" => Some(i64::from(match class {
                    "ConsoleCommandSender" => player.is_none(),
                    "Player" | "HumanEntity" | "Entity" | "LivingEntity" => player.is_some(),
                    _ => true,
                })),
                "sendMessage" if descriptor == "(Lnet/kyori/adventure/text/Component;)V" => {
                    let text = super::adventure::text_of(arg(0))?;
                    match player {
                        Some(player) => player.send_system_message(&text),
                        None => tracing::info!("{}", text.get_text()),
                    }
                    Some(0)
                }
                // shortcut: no sound is played; play it when a proof listens for sounds.
                "playSound" => Some(0),
                // Paper's: the teleport, then a future already completed with its success.
                "teleportAsync" if descriptor.starts_with("(Lorg/bukkit/Location;") => {
                    let player = player?;
                    let Some(Object::BukkitLocation(world, x, y, z, yaw, pitch)) = argument(arg(0)) else {
                        return Some(None);
                    };
                    let done = world.is_none_or(|world| Arc::ptr_eq(&world, &player.world()));
                    if done {
                        player.request_teleport(Vector3::new(x, y, z), yaw, pitch);
                    }
                    Some(add(Object::BukkitFuture(boolean(done)?)))
                }
                "sendMessage" if descriptor == "(Ljava/lang/String;)V" => {
                    let text = read_string(arg(0))?;
                    match player {
                        Some(player) => player.send_system_message(&TextComponent::from_legacy_string(&text)),
                        None => tracing::info!("{}", strip_codes(&text)),
                    }
                    Some(0)
                }
                "hasPermission" if descriptor == "(Ljava/lang/String;)Z" => {
                    Some(i64::from(permitted(player, &read_string(arg(0))?)))
                }
                "isOp" => Some(i64::from(player.is_none_or(|player| player.permission_lvl.load() as u8 > 0))),
                // Bukkit's: whether the player's data file was there; Pumpkin marks a new player
                // as played before it posts the join.
                "hasPlayedBefore" => {
                    let player = player?;
                    let root = world_named("world").map_or_else(|| player.world().level.level_folder.root_folder.clone(), |world| world.level.level_folder.root_folder.clone());
                    let file = root.join("players/data").join(format!("{}.dat", player.gameprofile.id));
                    Some(i64::from(file.is_file()))
                }
                "isOnline" => Some(i64::from(player.is_some_and(|player| SERVER.get().is_some_and(|server| server.get_player_by_uuid(player.gameprofile.id).is_some())))),
                "getName" => Some(string(&player.map_or_else(|| "CONSOLE".to_owned(), |player| player.gameprofile.name.clone()))),
                // Run as the player typed it, once the plugin's call is over.
                "performCommand" => {
                    let (player, server) = (player?, SERVER.get()?);
                    server.run_command(player.get_command_source(server), read_string(arg(0))?);
                    Some(1)
                }
                "getLocation" => Some(add(location(player.as_ref()?))),
                "getWorld" => Some(add(Object::World(player?.world()))),
                "teleport" if descriptor.starts_with("(Lorg/bukkit/Location;") => {
                    let player = player?;
                    let Some(Object::BukkitLocation(world, x, y, z, yaw, pitch)) = argument(arg(0)) else {
                        return Some(None);
                    };
                    // shortcut: a location in another level is refused; teleport across levels
                    // when a plugin's warp is in one.
                    if world.is_some_and(|world| !Arc::ptr_eq(&world, &player.world())) {
                        return Some(Some(0));
                    }
                    player.request_teleport(Vector3::new(x, y, z), yaw, pitch);
                    Some(1)
                }
                _ => None,
            }
        }
        // A plugin's `PluginDescriptionFile`, from its `plugin.yml`.
        ("PluginDescriptionFile" | "PluginMeta", _) => {
            let Some(Object::BukkitDescription(index)) = this else { return Some(None) };
            with(index, |plugin| {
                let descriptor = &plugin.descriptor;
                Some(match name {
                    "getName" => string(&descriptor.name),
                    "getVersion" => string(&descriptor.version),
                    "getMain" | "getMainClass" => string(&descriptor.main),
                    "getFullName" => string(&format!("{} v{}", descriptor.name, descriptor.version)),
                    "getAPIVersion" | "getApiVersion" => descriptor.api_version.as_deref().map_or(0, string),
                    "instanceof" => 1,
                    _ => return None,
                })
            })?
        }
        ("World", "getSpawnLocation") => match this? {
            Object::World(world) => {
                let (pos, yaw, pitch) = world.get_spawn_location();
                Some(add(Object::BukkitLocation(Some(world), f64::from(pos.0.x), f64::from(pos.0.y), f64::from(pos.0.z), yaw, pitch)))
            }
            _ => None,
        },
        ("World", "getEnvironment") => match this? {
            Object::World(world) => {
                let ordinal = match world.dimension.minecraft_name {
                    "minecraft:the_nether" => 1,
                    "minecraft:the_end" => 2,
                    "minecraft:overworld" => 0,
                    _ => 3,
                };
                Some(environment(ordinal))
            }
            _ => None,
        },
        ("World$Environment", field) if field.starts_with("static.") => {
            let ordinal = ["NORMAL", "NETHER", "THE_END", "CUSTOM"].iter().position(|known| *known == &field[7..])?;
            Some(environment(ordinal as u8))
        }
        ("World$Environment", "ordinal") => match this? {
            Object::BukkitEnvironment(ordinal) => Some(i64::from(ordinal)),
            _ => None,
        },
        ("Bukkit" | "Server", "getWorlds") => {
            let worlds: Vec<Item> = SERVER
                .get()
                .map(|server| server.worlds.load().iter().map(|world| Item::Object(Object::World(world.clone()))).collect())
                .unwrap_or_default();
            Some(add(Object::BukkitCollection(std::rc::Rc::new(worlds))))
        }
        ("Bukkit" | "Server", "getPluginCommand") => {
            let wanted = read_string(arg(0))?.to_lowercase();
            let plugins = PLUGINS.lock().unwrap_or_else(PoisonError::into_inner);
            let found = plugins.iter().enumerate().find_map(|(plugin, state)| {
                state.descriptor.commands.iter().position(|spec| spec.name.to_lowercase() == wanted).map(|at| (plugin, at))
            });
            drop(plugins);
            Some(found.map_or(0, |(plugin, at)| command_word(plugin, at)))
        }
        ("Sound" | "Sound$Type", field) if field.starts_with("static.") => Some(constant(Object::Inert, |known| matches!(known, Object::Inert))),
        ("Bukkit" | "Server", "getGlobalRegionScheduler" | "getAsyncScheduler") => {
            Some(constant(Object::BukkitScheduler, |known| matches!(known, Object::BukkitScheduler)))
        }
        ("GlobalRegionScheduler" | "AsyncScheduler", _) => schedule(name, descriptor, arguments),
        ("ScheduledTask", "cancel") => match this? {
            Object::BukkitTask(id) => {
                TASKS.lock().unwrap_or_else(PoisonError::into_inner).retain(|task| task.id != id);
                Some(0)
            }
            _ => None,
        },
        ("CompletableFuture", "thenAccept" | "thenRun" | "whenComplete") => match this? {
            Object::BukkitFuture(value) => {
                let module = MODULE.get()?;
                let words: Vec<i64> = match name {
                    "thenRun" => Vec::new(),
                    "whenComplete" => vec![value, 0],
                    _ => vec![value],
                };
                module.run_lambda(arg(0), &words)?.ok()?;
                Some(add(Object::BukkitFuture(0)))
            }
            _ => None,
        },
        ("CompletableFuture", "join" | "get") => match this? {
            Object::BukkitFuture(value) => Some(value),
            _ => None,
        },
        ("World", "getName") => match this? {
            Object::World(world) => Some(string(&world_name(&world))),
            _ => None,
        },
        ("World" | "WorldInfo", "instanceof") => Some(i64::from(matches!(this, Some(Object::World(_))))),
        ("Location", "<init>") => {
            let world = match argument(arg(0)) {
                Some(Object::World(world)) => Some(world),
                _ => None,
            };
            let at = |index: usize| f64::from_bits(arg(index) as u64);
            let (yaw, pitch) = if descriptor.contains("DDDFF") {
                (read_float(arg(4)), read_float(arg(5)))
            } else {
                (0.0, 0.0)
            };
            Some(add(Object::BukkitLocation(world, at(1), at(2), at(3), yaw, pitch)))
        }
        ("Location", _) => {
            let Some(Object::BukkitLocation(world, x, y, z, yaw, pitch)) = this else {
                return Some(match name {
                    "instanceof" => Some(0),
                    _ => None,
                });
            };
            match name {
                "instanceof" => Some(1),
                "getX" => Some(double_word(x)),
                "getY" => Some(double_word(y)),
                "getZ" => Some(double_word(z)),
                "getYaw" => Some(float_word(yaw)),
                "getPitch" => Some(float_word(pitch)),
                "getBlockX" => Some(i64::from(x.floor() as i32)),
                "getBlockY" => Some(i64::from(y.floor() as i32)),
                "getBlockZ" => Some(i64::from(z.floor() as i32)),
                "getWorld" => Some(world.map_or(0, |world| add(Object::World(world)))),
                _ => None,
            }
        }
        ("PluginCommand" | "Command", _) => {
            let Some(Object::BukkitCommand(plugin, at)) = this else {
                return Some(None);
            };
            match name {
                "setExecutor" => {
                    retain();
                    with(plugin, |state| state.executors.insert(at, arg(0)));
                    Some(0)
                }
                "setTabCompleter" => {
                    retain();
                    with(plugin, |state| state.completers.insert(at, arg(0)));
                    Some(0)
                }
                "getName" | "getLabel" => with(plugin, |state| string(&state.descriptor.commands[at].name)),
                "getUsage" => with(plugin, |state| string(&state.descriptor.commands[at].usage)),
                "getDescription" => with(plugin, |state| string(&state.descriptor.commands[at].description)),
                "getPermission" => with(plugin, |state| {
                    state.descriptor.commands[at].permission.as_deref().map_or(0, string)
                }),
                "getPlugin" => Some(plugin_word(plugin)),
                "instanceof" => Some(1),
                _ => None,
            }
        }
        ("YamlConfiguration", "loadConfiguration") => match argument(arg(0))? {
            Object::Path(file) => Some(add(Object::BukkitConfig(load_doc(&file, None), Arc::from("")))),
            _ => None,
        },
        ("YamlConfiguration", "<init>") => Some(add(Object::BukkitConfig(
            ConfigDoc::new(BukkitYaml::Section(Vec::new()), None),
            Arc::from(""),
        ))),
        ("FileConfigurationOptions" | "MemoryConfigurationOptions" | "ConfigurationOptions" | "YamlConfigurationOptions", _) => {
            let Some(Object::BukkitOptions(doc)) = this else {
                return Some(None);
            };
            match name {
                "copyDefaults" if descriptor.starts_with("(Z)") => {
                    doc.copy_defaults.store(arg(0) != 0, std::sync::atomic::Ordering::Relaxed);
                    Some(add(Object::BukkitOptions(doc)))
                }
                "copyDefaults" => Some(i64::from(doc.copy_defaults.load(std::sync::atomic::Ordering::Relaxed))),
                // The header and comments the options set: saving keeps the tree's own.
                "header" if descriptor.starts_with("(Ljava/lang/String;)") => {
                    *doc.header.lock().unwrap_or_else(PoisonError::into_inner) = read_string(arg(0));
                    Some(add(Object::BukkitOptions(doc)))
                }
                "setHeader" | "parseComments" | "copyHeader" | "indent" | "width" => Some(add(Object::BukkitOptions(doc))),
                _ => None,
            }
        }
        ("FileConfiguration" | "YamlConfiguration" | "ConfigurationSection" | "MemorySection" | "MemoryConfiguration" | "Configuration", _) => {
            let Some(Object::BukkitConfig(doc, base)) = this else {
                return Some(match name {
                    "instanceof" => Some(0),
                    _ => None,
                });
            };
            config_call(&doc, &base, name, descriptor, arguments)
        }
        _ => None,
    };
    Some(answer)
}

fn environment(ordinal: u8) -> i64 {
    constant(Object::BukkitEnvironment(ordinal), |known| matches!(known, Object::BukkitEnvironment(other) if *other == ordinal))
}

fn server_word() -> i64 {
    constant(Object::BukkitServer, |known| matches!(known, Object::BukkitServer))
}

/// A `ConfigurationSection` call on the section at `base`.
fn config_call(doc: &Arc<ConfigDoc>, base: &str, name: &str, descriptor: &str, arguments: &[i64]) -> Option<i64> {
    let arg = |at: usize| arguments.get(at).copied().unwrap_or_default();
    let path = || read_string(arg(0)).map(|path| full_path(base, &path));
    // With an explicit default, Bukkit does not read the defaults' value.
    let has_default = descriptor.starts_with("(Ljava/lang/String;") && !descriptor.starts_with("(Ljava/lang/String;)");
    let value = |path: &str| lookup(doc, path, !has_default);
    Some(match name {
        "instanceof" => 1,
        "getString" => match value(&path()?) {
            Some(found) if !matches!(found, BukkitYaml::Section(_) | BukkitYaml::List(_)) => {
                found.scalar_text().map_or(0, |text| string(&text))
            }
            _ if has_default => arg(1),
            _ => 0,
        },
        "getInt" => {
            let found = value(&path()?);
            let number = match found {
                Some(BukkitYaml::Int(value)) => value as i32,
                Some(BukkitYaml::Float(value)) => value as i32,
                _ if has_default => arg(1) as i32,
                _ => 0,
            };
            i64::from(number)
        }
        "getLong" => match value(&path()?) {
            Some(BukkitYaml::Int(value)) => value,
            Some(BukkitYaml::Float(value)) => value as i64,
            _ if has_default => arg(1),
            _ => 0,
        },
        "getDouble" => {
            let number = match value(&path()?) {
                Some(BukkitYaml::Int(value)) => value as f64,
                Some(BukkitYaml::Float(value)) => value,
                _ if has_default => f64::from_bits(arg(1) as u64),
                _ => 0.0,
            };
            double_word(number)
        }
        "getBoolean" => match value(&path()?) {
            Some(BukkitYaml::Bool(value)) => i64::from(value),
            _ if has_default => arg(1),
            _ => 0,
        },
        "getStringList" => {
            let list = pumpkin_hybrid_compat::aot::general_runtime::array_list()?;
            if let Some(BukkitYaml::List(items)) = value(&path()?) {
                for item in items {
                    if let Some(text) = item.scalar_text() {
                        pumpkin_hybrid_compat::aot::general_runtime::list_push(list, string(&text))?;
                    }
                }
            }
            list
        }
        "get" => match value(&path()?) {
            Some(found) => yaml_word(doc, &path()?, &found),
            None if has_default => arg(1),
            None => 0,
        },
        "contains" | "isSet" => i64::from(lookup(doc, &path()?, name == "contains").is_some()),
        "isConfigurationSection" => i64::from(matches!(value(&path()?), Some(BukkitYaml::Section(_)))),
        "isString" => i64::from(matches!(value(&path()?), Some(BukkitYaml::Str(_)))),
        "isInt" => i64::from(matches!(value(&path()?), Some(BukkitYaml::Int(_)))),
        "isList" => i64::from(matches!(value(&path()?), Some(BukkitYaml::List(_)))),
        "isBoolean" => i64::from(matches!(value(&path()?), Some(BukkitYaml::Bool(_)))),
        // A section only the defaults have becomes an empty one of the configuration's own, as
        // `MemorySection.getConfigurationSection` makes it.
        "getConfigurationSection" => {
            let path = path()?;
            match (lookup(doc, &path, false), lookup(doc, &path, true)) {
                (Some(BukkitYaml::Section(_)), _) => add(Object::BukkitConfig(doc.clone(), Arc::from(path))),
                (None, Some(BukkitYaml::Section(_))) => {
                    doc.tree
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .set(&path, Some(BukkitYaml::Section(Vec::new())));
                    add(Object::BukkitConfig(doc.clone(), Arc::from(path)))
                }
                _ => 0,
            }
        }
        "createSection" => {
            let path = path()?;
            doc.tree
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .set(&path, Some(BukkitYaml::Section(Vec::new())));
            add(Object::BukkitConfig(doc.clone(), Arc::from(path)))
        }
        "addDefault" => {
            let path = path()?;
            let value = word_yaml(arg(1));
            let mut defaults = doc.defaults.lock().unwrap_or_else(PoisonError::into_inner);
            defaults.get_or_insert_with(|| BukkitYaml::Section(Vec::new())).set(&path, value);
            0
        }
        "set" => {
            let path = path()?;
            let value = word_yaml(arg(1));
            doc.tree.lock().unwrap_or_else(PoisonError::into_inner).set(&path, value);
            0
        }
        "getKeys" => {
            let keys = {
                let tree = doc.tree.lock().unwrap_or_else(PoisonError::into_inner);
                tree.get(base).map(|section| section.keys(arg(0) != 0)).unwrap_or_default()
            };
            // A `LinkedHashSet` of the server's, which the module iterates through it.
            add(Object::BukkitCollection(std::rc::Rc::new(keys.into_iter().map(Item::Text).collect())))
        }
        "getName" => string(base.rsplit('.').next().unwrap_or_default()),
        "getCurrentPath" => string(base),
        "save" => {
            let Some(Object::Path(file)) = argument(arg(0)) else {
                return None;
            };
            let text = doc.dump();
            if let Some(parent) = file.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            std::fs::write(&file, text).ok()?;
            0
        }
        "saveToString" => string(&doc.dump()),
        "options" => add(Object::BukkitOptions(doc.clone())),
        "load" => {
            let Some(Object::Path(file)) = argument(arg(0)) else {
                return None;
            };
            let text = std::fs::read_to_string(file).ok()?;
            *doc.tree.lock().unwrap_or_else(PoisonError::into_inner) = BukkitYaml::parse(&text).ok()?;
            *doc.comments.lock().unwrap_or_else(PoisonError::into_inner) = pumpkin_hybrid_compat::aot::YamlComments::parse(&text);
            0
        }
        _ => return None,
    })
}

/// `registerEvents(listener, plugin)`: the listener's `@EventHandler` methods.
fn register_events(listener: i64, plugin: i64) {
    let Some(module) = MODULE.get() else { return };
    let Some(Object::BukkitPlugin(index)) = argument(plugin) else { return };
    let class = match argument(listener) {
        Some(Object::BukkitPlugin(own)) => with(own, |state| state.descriptor.main.replace('.', "/")),
        _ => module.class_of(listener).map(|(class, _)| class.to_owned()),
    };
    let Some(class) = class else { return };
    let subscribers = SUBSCRIBERS.get().map_or(&[][..], Vec::as_slice);
    let mut handlers = HANDLERS.lock().unwrap_or_else(PoisonError::into_inner);
    for (at, subscriber) in subscribers.iter().enumerate() {
        if subscriber.class != class || subscriber.is_static {
            continue;
        }
        // One parameter, the event; Bukkit ignores what the method returns.
        let Some(event) = subscriber
            .descriptor
            .strip_prefix("(L")
            .and_then(|rest| rest.split_once(";)"))
            .map(|(event, _)| event)
            .filter(|event| !event.contains(';'))
        else {
            continue;
        };
        handlers.push(Handler {
            plugin: index,
            event: event.to_owned(),
            priority: subscriber.priority,
            receive_canceled: subscriber.receive_canceled,
            subscriber: at,
            this: listener,
        });
    }
}

const JOIN: &str = "org/bukkit/event/player/PlayerJoinEvent";
const QUIT: &str = "org/bukkit/event/player/PlayerQuitEvent";
const MOVE: &str = "org/bukkit/event/player/PlayerMoveEvent";
const RESPAWN: &str = "org/bukkit/event/player/PlayerRespawnEvent";
const DEATH: &str = "org/bukkit/event/entity/PlayerDeathEvent";
const CHAT: &str = "org/bukkit/event/player/AsyncPlayerChatEvent";

/// A Bukkit event as its handlers see it: the player, the message it would broadcast (legacy
/// text, `None` for `null`), the locations of a move or a respawn, and its cancellation.
pub(super) struct Posted {
    class: &'static str,
    player: Arc<Player>,
    message: std::cell::RefCell<Option<String>>,
    from: Option<Object>,
    to: std::cell::RefCell<Option<Object>>,
    cancelled: std::cell::Cell<bool>,
}

/// Whether a handler waits for `class`.
fn listens(class: &str) -> bool {
    HANDLERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .any(|handler| handler.event == class)
}

/// Runs the handlers of the event, `LOWEST` first and in registration order within a
/// priority, those that ignore cancelled events skipped once one cancelled it. Each runs in an
/// arena of its own that stays if something it made escaped.
fn fire(posted: &std::rc::Rc<Posted>) {
    let Some(module) = MODULE.get() else { return };
    // Collected first: a handler may register another, which takes the lock.
    let mut handlers: Vec<(usize, bool, usize, i64)> = HANDLERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter(|handler| handler.event == posted.class && with(handler.plugin, |plugin| plugin.enabled).unwrap_or(false))
        .map(|handler| (handler.priority, handler.receive_canceled, handler.subscriber, handler.this))
        .collect();
    handlers.sort_by_key(|(priority, ..)| *priority);
    let subscribers = SUBSCRIBERS.get().map_or(&[][..], Vec::as_slice);
    for (_, receive_canceled, subscriber, this) in handlers {
        if posted.cancelled.get() && !receive_canceled {
            continue;
        }
        let Some(method) = subscribers.get(subscriber) else { continue };
        let outcome = reclaimable(module, || {
            super::together(|| {
                let event = add(Object::BukkitEvent(posted.clone()));
                module.call(&method.class, &method.name, &method.descriptor, &[this, event]).ok()
            })
        });
        report(&format!("{}.{}", method.class, method.name), outcome.ok().flatten());
    }
}

/// An event's getters and setters.
fn event_call(posted: &std::rc::Rc<Posted>, class: &str, name: &str, descriptor: &str, arguments: &[i64]) -> Option<i64> {
    let arg = |at: usize| arguments.get(at).copied().unwrap_or_default();
    let set_message = |word: i64| {
        *posted.message.borrow_mut() = read_string(word);
    };
    Some(match name {
        "getPlayer" | "getEntity" => add(Object::Player(posted.player.clone())),
        "getJoinMessage" | "getQuitMessage" | "getDeathMessage" => {
            posted.message.borrow().as_deref().map_or(0, string)
        }
        "setJoinMessage" | "setQuitMessage" | "setDeathMessage" if descriptor == "(Ljava/lang/String;)V" => {
            set_message(arg(0));
            0
        }
        "getMessage" => posted.message.borrow().as_deref().map_or(0, string),
        "setMessage" => {
            set_message(arg(0));
            0
        }
        "isAsynchronous" => i64::from(posted.class == CHAT),
        "isCancelled" => i64::from(posted.cancelled.get()),
        "setCancelled" if matches!(posted.class, MOVE | CHAT) => {
            posted.cancelled.set(arg(0) != 0);
            0
        }
        "getFrom" => add(posted.from.clone()?),
        "getTo" | "getRespawnLocation" => posted.to.borrow().clone().map_or(0, add),
        "setTo" | "setRespawnLocation" => {
            *posted.to.borrow_mut() = argument(arg(0));
            0
        }
        "getEventName" => string(posted.class.rsplit('/').next().unwrap_or_default()),
        "instanceof" => i64::from(posted.class.ends_with(&format!("/{class}")) || matches!(class, "Event" | "PlayerEvent")),
        _ => return None,
    })
}

fn posted(class: &'static str, player: &Arc<Player>, message: Option<String>) -> std::rc::Rc<Posted> {
    std::rc::Rc::new(Posted {
        class,
        player: player.clone(),
        message: std::cell::RefCell::new(message),
        from: None,
        to: std::cell::RefCell::new(None),
        cancelled: std::cell::Cell::new(false),
    })
}

/// The Pumpkin events the plugins' handlers come from. Each plugin registers them, as Pumpkin
/// drops a plugin's handlers when it unloads; only the first enabled plugin's run them.
fn register_events_for(context: &Context, index: usize) {
    use pumpkin_core::plugin::api::EventPriority;
    context.register_event::<PlayerJoinEvent, _>(Arc::new(Events(index)), EventPriority::Normal, true);
    context.register_event::<PlayerLeaveEvent, _>(Arc::new(Events(index)), EventPriority::Normal, true);
    context.register_event::<PlayerMoveEvent, _>(Arc::new(Events(index)), EventPriority::Normal, true);
    context.register_event::<PlayerRespawnEvent, _>(Arc::new(Events(index)), EventPriority::Normal, true);
    context.register_event::<PlayerDeathEvent, _>(Arc::new(Events(index)), EventPriority::Normal, true);
    context.register_event::<ServerTickEndEvent, _>(Arc::new(Events(index)), EventPriority::Normal, true);
    context.register_event::<PlayerChatEvent, _>(Arc::new(Events(index)), EventPriority::Normal, true);
}

/// Whether `index` is the first enabled plugin, whose handlers fire the events.
fn leads(index: usize) -> bool {
    PLUGINS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .position(|plugin| plugin.enabled)
        == Some(index)
}

struct Events(usize);

fn legacy(text: &TextComponent) -> String {
    text.to_legacy_string(pumpkin_util::translation::Locale::EnUs)
}

/// The message a handler left: the event's text when unchanged, else the legacy text, and a
/// cancelled broadcast for `null`.
fn message_back(posted: &Posted, before: &str, text: &mut TextComponent, cancelled: &mut bool) {
    match posted.message.borrow().as_deref() {
        None => *cancelled = true,
        Some(after) if after != before => *text = TextComponent::from_legacy_string(after),
        Some(_) => {}
    }
}

impl EventHandler<PlayerJoinEvent> for Events {
    fn handle_blocking<'a>(&'a self, _server: &'a Arc<Server>, event: &'a mut PlayerJoinEvent) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if !leads(self.0) || !listens(JOIN) {
                return;
            }
            let before = legacy(&event.join_message);
            let posted = posted(JOIN, &event.player, Some(before.clone()));
            fire(&posted);
            message_back(&posted, &before, &mut event.join_message, &mut event.cancelled);
        })
    }
}

impl EventHandler<PlayerLeaveEvent> for Events {
    fn handle_blocking<'a>(&'a self, _server: &'a Arc<Server>, event: &'a mut PlayerLeaveEvent) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if !leads(self.0) || !listens(QUIT) {
                return;
            }
            let before = legacy(&event.leave_message);
            let posted = posted(QUIT, &event.player, Some(before.clone()));
            fire(&posted);
            message_back(&posted, &before, &mut event.leave_message, &mut event.cancelled);
        })
    }
}

impl EventHandler<PlayerDeathEvent> for Events {
    fn handle_blocking<'a>(&'a self, _server: &'a Arc<Server>, event: &'a mut PlayerDeathEvent) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if !leads(self.0) || !listens(DEATH) {
                return;
            }
            let before = legacy(&event.death_message);
            let posted = posted(DEATH, &event.player, Some(before.clone()));
            fire(&posted);
            // A `null` death message broadcasts nothing; the player still dies.
            let mut silent = false;
            message_back(&posted, &before, &mut event.death_message, &mut silent);
            if silent {
                event.death_message = TextComponent::text(String::new());
            }
        })
    }
}

/// `AsyncPlayerChatEvent`: its message, which Pumpkin decorates and sends after it, as legacy
/// text the client shows with its colours.
// shortcut: the event runs on the server's thread, not asynchronously; `getRecipients` and
// `setFormat` are not served.
impl EventHandler<PlayerChatEvent> for Events {
    fn handle_blocking<'a>(&'a self, _server: &'a Arc<Server>, event: &'a mut PlayerChatEvent) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if !leads(self.0) || !listens(CHAT) {
                return;
            }
            let posted = posted(CHAT, &event.player, Some(event.message.clone()));
            fire(&posted);
            if posted.cancelled.get() {
                event.cancelled = true;
            }
            if let Some(message) = posted.message.borrow().clone() {
                event.message = message;
            }
        })
    }
}

impl EventHandler<PlayerMoveEvent> for Events {
    fn handle_blocking<'a>(&'a self, _server: &'a Arc<Server>, event: &'a mut PlayerMoveEvent) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if !leads(self.0) || !listens(MOVE) {
                return;
            }
            let entity = event.player.get_entity();
            let (yaw, pitch) = (entity.yaw.load(), entity.pitch.load());
            let world = Some(event.player.world());
            let at = |position: Vector3<f64>| Object::BukkitLocation(world.clone(), position.x, position.y, position.z, yaw, pitch);
            let posted = std::rc::Rc::new(Posted {
                class: MOVE,
                player: event.player.clone(),
                message: std::cell::RefCell::new(None),
                from: Some(at(event.from)),
                to: std::cell::RefCell::new(Some(at(event.to))),
                cancelled: std::cell::Cell::new(false),
            });
            fire(&posted);
            if posted.cancelled.get() {
                event.cancelled = true;
            }
        })
    }
}

impl EventHandler<PlayerRespawnEvent> for Events {
    fn handle_blocking<'a>(&'a self, _server: &'a Arc<Server>, event: &'a mut PlayerRespawnEvent) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if !leads(self.0) || !listens(RESPAWN) {
                return;
            }
            let location = Object::BukkitLocation(Some(event.respawned_world.clone()), event.position.x, event.position.y, event.position.z, event.yaw, event.pitch);
            let posted = std::rc::Rc::new(Posted {
                class: RESPAWN,
                player: event.player.clone(),
                message: std::cell::RefCell::new(None),
                from: None,
                to: std::cell::RefCell::new(Some(location)),
                cancelled: std::cell::Cell::new(false),
            });
            fire(&posted);
            // shortcut: a respawn location in another level keeps the event's level; move it
            // when a plugin sends players across levels on respawn.
            if let Some(Object::BukkitLocation(_, x, y, z, yaw, pitch)) = posted.to.borrow().clone() {
                event.position = Vector3::new(x, y, z);
                event.yaw = yaw;
                event.pitch = pitch;
            }
        })
    }
}

/// A scheduled task: its target (a lambda or an object's `run`), when it runs next and its
/// period in ticks (0 runs once).
struct Task {
    id: u64,
    plugin: usize,
    target: i64,
    due: u64,
    period: u64,
}

static TASKS: Mutex<Vec<Task>> = Mutex::new(Vec::new());
static TICK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static NEXT_TASK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// `runTask`, `runTaskLater` and `runTaskTimer` (and their asynchronous forms, which run on the
/// main thread here), with a `Runnable` or a `Consumer<BukkitTask>`.
// shortcut: asynchronous tasks run on the server's tick; give them a thread of their own when a
// plugin blocks in one.
fn schedule(name: &str, descriptor: &str, arguments: &[i64]) -> Option<i64> {
    let arg = |at: usize| arguments.get(at).copied().unwrap_or_default();
    let Some(Object::BukkitPlugin(plugin)) = argument(arg(0)) else { return None };
    // Bukkit's and Paper's (Folia's global region) schedulers.
    let (delay, period) = match name {
        "runTask" | "runTaskAsynchronously" | "scheduleSyncDelayedTask" | "execute" | "run" | "runNow" if arguments.len() == 2 => (0, 0),
        "runTaskLater" | "runTaskLaterAsynchronously" | "scheduleSyncDelayedTask" | "runDelayed" => (arg(2), 0),
        "runTaskTimer" | "runTaskTimerAsynchronously" | "scheduleSyncRepeatingTask" | "runAtFixedRate" => (arg(2), arg(3).max(1)),
        "cancelTasks" => {
            TASKS.lock().unwrap_or_else(PoisonError::into_inner).retain(|task| task.plugin != plugin);
            return Some(0);
        }
        _ => return None,
    };
    // The task lives until it runs or is cancelled: what it captures stays.
    retain();
    let id = NEXT_TASK.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    TASKS.lock().unwrap_or_else(PoisonError::into_inner).push(Task {
        id,
        plugin,
        target: arg(1),
        // A delay of 0 runs at the end of the current tick, as Bukkit's next tick.
        due: TICK.load(std::sync::atomic::Ordering::Relaxed) + u64::try_from(delay.max(1)).unwrap_or(1),
        period: u64::try_from(period).unwrap_or(0),
    });
    Some(if descriptor.ends_with(")I") {
        id as i64
    } else if descriptor.ends_with(")V") {
        0
    } else {
        constant(Object::BukkitTask(id), |known| matches!(known, Object::BukkitTask(other) if *other == id))
    })
}

/// Runs the tasks due at the end of this tick.
fn run_tasks() {
    let tick = TICK.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    let Some(module) = MODULE.get() else { return };
    let due: Vec<(u64, i64)> = {
        let mut tasks = TASKS.lock().unwrap_or_else(PoisonError::into_inner);
        let due = tasks.iter().filter(|task| task.due <= tick).map(|task| (task.id, task.target)).collect();
        for task in tasks.iter_mut().filter(|task| task.due <= tick) {
            task.due = if task.period > 0 { tick + task.period } else { u64::MAX };
        }
        tasks.retain(|task| task.due != u64::MAX);
        due
    };
    for (id, target) in due {
        let outcome = reclaimable(module, || {
            super::together(|| {
                if let Some(((_, _, descriptor), captured)) = module.lambda_call(target) {
                    // A `Runnable` takes nothing; a `Consumer` of the task takes its task.
                    let parameters = descriptor.split(')').next().map_or(0, |list| {
                        list.trim_start_matches('(').split(';').filter(|part| !part.is_empty()).count()
                    });
                    let words = if parameters > captured.len() {
                        vec![constant(Object::BukkitTask(id), |known| matches!(known, Object::BukkitTask(other) if *other == id))]
                    } else {
                        Vec::new()
                    };
                    return module.run_lambda(target, &words)?.ok();
                }
                call_on(module, target, "run", "()V", &[])
            })
        });
        report("tarea", outcome.ok().flatten());
    }
}

impl EventHandler<ServerTickEndEvent> for Events {
    fn handle_blocking<'a>(&'a self, _server: &'a Arc<Server>, _event: &'a mut ServerTickEndEvent) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if leads(self.0) {
                run_tasks();
            }
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn translates_alternate_colour_codes() {
        assert_eq!(super::translate_codes('&', "&aHi &zno &L"), "§aHi &zno §l");
    }
}

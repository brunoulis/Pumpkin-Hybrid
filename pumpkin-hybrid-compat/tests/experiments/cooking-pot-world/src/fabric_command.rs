use super::aot_plugins::{PilotLoader, metadata};
use pumpkin_command::{errors::error_types::LiteralCommandErrorType, node::CommandExecutorResult};
use pumpkin_core::{
    command::{
        argument_builder::{ArgumentBuilder, argument, command, literal},
        argument_types::core::{integer::IntegerArgumentType, string::StringArgumentType},
        context::{command_context::CommandContext, command_source::CommandSource},
        node::{
            CommandExecutor, Requirement,
            detached::{CommandDetachedNode, DetachedNode},
        },
        suggestion::{
            provider::{SuggestionProvider, SuggestionProviderResult},
            suggestions::SuggestionsBuilder,
        },
    },
    plugin::api::{Context, Plugin, PluginFuture},
    world::BlockFlags,
};
use pumpkin_data::{Block, statistic::CustomStatistic};
use pumpkin_hybrid_compat::{
    Result,
    aot::fabric_command::{
        CommandNode, CommandPermission, FabricEffect, FabricStatistic, FlightEffect, FlightTarget,
        MAX_INTEGER_ARGUMENTS, PreparedFabricCommand, prepare_fabric_commands,
    },
};
use pumpkin_util::{
    PermissionLvl,
    math::position::BlockPos,
    permission::{Permission, PermissionDefault},
    text::TextComponent,
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

pub(super) fn loader(jar: PathBuf, cache: &Path) -> Result<PilotLoader> {
    let modules = prepare_fabric_commands(&jar, cache)
        .map_err(|error| format!("AOT Fabric en {}: {error}", jar.display()))?;
    let first = modules
        .first()
        .ok_or("El JAR Fabric no contiene comandos")?;
    let info = &first.identity;
    let identity = metadata(&info.id, &info.version, "");
    let artifacts = vec![(first.module.clone(), first.cache_hit)];
    let resolve = |name: Option<&str>| {
        name.map(|name| {
            Block::from_name(name).ok_or_else(|| {
                format!(
                    "{}: bloque vanilla desconocido minecraft:{name}",
                    jar.display()
                )
            })
        })
        .transpose()
    };
    let commands = modules
        .into_iter()
        .map(|module| {
            let target = resolve(module.identity.block.as_deref())?;
            let expected = resolve(module.identity.expected_block.as_deref())?;
            Ok(FabricCommand {
                module: Arc::new(module),
                target,
                expected,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(PilotLoader::new(
        jar,
        artifacts,
        Arc::new(FabricCommands(commands)),
        identity,
    ))
}

struct FabricCommands(Vec<FabricCommand>);

#[derive(Clone)]
struct FabricCommand {
    module: Arc<PreparedFabricCommand>,
    target: Option<&'static Block>,
    expected: Option<&'static Block>,
}

impl Plugin for FabricCommands {
    fn on_load(&self, context: Arc<Context>) -> PluginFuture<'_, std::result::Result<(), String>> {
        Box::pin(async move {
            let find_conflict =
                |dispatcher: &pumpkin_core::command::node::dispatcher::CommandDispatcher| {
                    self.0
                        .iter()
                        .map(|command| &command.module.identity.command)
                        .find(|name| dispatcher.has_command(name))
                };
            let dispatchers = &context.server.command_dispatcher;
            if let Some(name) = find_conflict(&dispatchers.load()) {
                return Err(format!("El comando /{name} ya está registrado"));
            }
            let mut permissions = Vec::new();
            let registrations = self
                .0
                .chunk_by(|left, right| {
                    left.module.identity.command == right.module.identity.command
                })
                .map(|commands| {
                    registration(commands, &context.get_metadata().name, &mut permissions)
                })
                .collect::<Vec<_>>();
            for permission in &permissions {
                if context
                    .permission_manager
                    .get_permission(&permission.node)
                    .is_some()
                {
                    return Err(format!("El permiso {} ya está registrado", permission.node));
                }
            }
            for permission in permissions {
                context.register_permission(permission)?;
            }
            let mut conflict = None;
            dispatchers.rcu(|dispatcher| {
                conflict = find_conflict(dispatcher);
                if conflict.is_some() {
                    return Arc::clone(dispatcher);
                }
                let mut dispatcher = (**dispatcher).clone();
                for node in &registrations {
                    dispatcher.register(node.clone());
                }
                Arc::new(dispatcher)
            });
            if let Some(name) = conflict {
                return Err(format!("El comando /{name} ya está registrado"));
            }
            context.reload_commands_for_everyone();
            Ok(())
        })
    }
}

fn registration(
    commands: &[FabricCommand],
    plugin: &str,
    permissions: &mut Vec<Permission>,
) -> CommandDetachedNode {
    let info = &commands[0].module.identity;
    let permission = format!("{}:command.{}", info.id, info.command);
    let root = command(info.command.clone(), "");
    let mut node: CommandDetachedNode = configure(
        root,
        commands,
        0,
        &permission,
        Some(info.permission),
        permissions,
    )
    .into();
    node.meta.source = Some(plugin.to_owned());
    node
}

fn configure<B: ArgumentBuilder>(
    mut builder: B,
    commands: &[FabricCommand],
    depth: usize,
    permission: &str,
    requirement: Option<CommandPermission>,
    permissions: &mut Vec<Permission>,
) -> B {
    if let Some(CommandPermission::Level(level)) = requirement {
        let default = match level {
            0 => PermissionDefault::Allow,
            1 => PermissionDefault::Op(PermissionLvl::One),
            2 => PermissionDefault::Op(PermissionLvl::Two),
            3 => PermissionDefault::Op(PermissionLvl::Three),
            4 => PermissionDefault::Op(PermissionLvl::Four),
            _ => unreachable!("verified Fabric permission level"),
        };
        permissions.push(Permission::new(permission, "", default));
        let permission = permission.to_owned();
        builder = builder.requires(Requirement(Arc::new(move |source: &CommandSource| {
            source.has_permission(&permission)
        })));
    } else if let Some(CommandPermission::Operator { allow_non_player }) = requirement {
        builder = builder.requires(Requirement(Arc::new(move |source: &CommandSource| {
            let Some(player) = source.player_or_none() else {
                return allow_non_player;
            };
            source.server.as_ref().is_some_and(|server| {
                server
                    .data
                    .operator_config
                    .read()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .ops
                    .iter()
                    .any(|operator| operator.uuid == player.gameprofile.id)
            })
        })));
    }
    let children = match commands.split_first() {
        Some((callback, children)) if callback.module.identity.path.len() == depth => {
            builder = builder.executes(callback.clone());
            children
        }
        _ => commands,
    };
    for children in children.chunk_by(|left, right| {
        left.module.identity.path[depth] == right.module.identity.path[depth]
    }) {
        let step = &children[0].module.identity.path[depth];
        let permission = format!("{permission}.{}", step.node.name());
        let child: DetachedNode = match &step.node {
            CommandNode::Literal(name) => configure(
                literal(name.clone()),
                children,
                depth + 1,
                &permission,
                step.permission,
                permissions,
            )
            .into(),
            CommandNode::Integer(spec) => configure(
                argument(
                    spec.name.clone(),
                    IntegerArgumentType::new(spec.min, spec.max),
                ),
                children,
                depth + 1,
                &permission,
                step.permission,
                permissions,
            )
            .into(),
            CommandNode::Text {
                name,
                suggest_players,
            } => {
                let argument = argument(name.clone(), StringArgumentType::QuotablePhrase);
                let argument = if *suggest_players {
                    argument.suggests(OnlinePlayerNames)
                } else {
                    argument
                };
                configure(
                    argument,
                    children,
                    depth + 1,
                    &permission,
                    step.permission,
                    permissions,
                )
                .into()
            }
        };
        builder = builder.then(child);
    }
    builder
}

struct OnlinePlayerNames;

impl SuggestionProvider for OnlinePlayerNames {
    fn suggest(
        &self,
        context: &CommandContext,
        mut builder: SuggestionsBuilder,
    ) -> SuggestionProviderResult {
        let prefix = builder.remaining().to_lowercase();
        for player in context.server().get_all_players() {
            let name = &player.gameprofile.name;
            let lower = name.to_lowercase();
            if lower.starts_with(&prefix)
                || lower
                    .match_indices('_')
                    .any(|(index, _)| lower[index + 1..].starts_with(&prefix))
            {
                builder = builder.suggest(name.clone());
            }
        }
        builder.build()
    }
}

impl CommandExecutor for FabricCommand {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        static FAILED: LiteralCommandErrorType =
            LiteralCommandErrorType::new("Falló el callback AOT del comando Fabric");
        let specs = &self.module.identity.arguments;
        let mut input = [0; MAX_INTEGER_ARGUMENTS];
        let arguments = &mut input[..specs.len()];
        for (slot, spec) in arguments.iter_mut().zip(specs) {
            *slot = IntegerArgumentType::get(context, &spec.name)?;
        }
        let failed = |error| {
            tracing::error!("{}: {error}", self.module.identity.command);
            FAILED.create_without_context()
        };
        if let Some(target) = &self.module.identity.flight {
            let named;
            let player = match target {
                FlightTarget::Source => Some(context.source.player_or_err()?),
                FlightTarget::Named(argument) => {
                    named = context
                        .server()
                        .get_player_by_name(StringArgumentType::get(context, argument)?);
                    named.as_deref()
                }
            };
            let effect = if let Some(player) = player {
                let mut abilities = player
                    .abilities
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let effect = self
                    .module
                    .run_flight(Some((&player.gameprofile.name, abilities.allow_flying)))
                    .map_err(failed)?;
                if let FlightEffect::Change { allow_flying, .. } = &effect {
                    abilities.allow_flying = *allow_flying;
                    if !allow_flying {
                        abilities.flying = false;
                    }
                    drop(abilities);
                    player.send_abilities_update();
                }
                effect
            } else {
                self.module.run_flight(None).map_err(failed)?
            };
            return match effect {
                FlightEffect::Change {
                    message,
                    result,
                    broadcast,
                    ..
                } => {
                    context
                        .source
                        .send_feedback(TextComponent::text(message), broadcast);
                    Ok(result)
                }
                FlightEffect::Missing { message, result } => {
                    context
                        .source
                        .send_error(TextComponent::text(message.to_owned()));
                    Ok(result)
                }
            };
        }
        let statistic = self.module.identity.statistic;
        let mut effect = if let Some(statistic) = statistic {
            let player = context.source.player_or_err()?;
            let statistic = match statistic {
                FabricStatistic::PlayTime => CustomStatistic::PlayTime,
                FabricStatistic::TotalWorldTime => CustomStatistic::TotalWorldTime,
                FabricStatistic::Deaths => CustomStatistic::Deaths,
                FabricStatistic::PlayerKills => CustomStatistic::PlayerKills,
                FabricStatistic::MobKills => CustomStatistic::MobKills,
            };
            self.module
                .run_statistic(player.get_custom_stat(statistic))
                .map_err(failed)?
        } else {
            self.module.run(arguments).map_err(failed)?
        };
        if let FabricEffect::CheckBlock([x, y, z]) = effect {
            let position = BlockPos::new(x, y, z);
            let Some(state) = context
                .source
                .world
                .as_ref()
                .and_then(|world| world.get_block_state_id_if_loaded(&position))
            else {
                return Ok(0);
            };
            let target = self.target.ok_or_else(|| FAILED.create_without_context())?;
            let matches = Block::from_state_id(state).id == target.id;
            effect = self
                .module
                .finish_block_check(arguments, matches)
                .map_err(failed)?;
        }
        match effect {
            FabricEffect::Message { message, result } => {
                let text = TextComponent::text(message.into_owned());
                if statistic.is_some() {
                    context
                        .source
                        .send_feedback(text, self.module.broadcasts_statistic_feedback());
                } else if !context.source.silent {
                    if let Some(player) = context.source.player_or_none() {
                        player.send_system_message(&text);
                    } else {
                        context.source.output.send_message(text);
                    }
                }
                Ok(result)
            }
            FabricEffect::SetBlock([x, y, z]) => {
                let Some(world) = &context.source.world else {
                    return Ok(0);
                };
                let target = self
                    .target
                    .ok_or_else(|| FAILED.create_without_context())?
                    .default_state
                    .id;
                let position = BlockPos::new(x, y, z);
                let changed = world
                    .set_block_state_if(&position, target, BlockFlags::NOTIFY_ALL, |old| {
                        old != target
                            && self
                                .expected
                                .is_none_or(|block| Block::from_state_id(old).id == block.id)
                    })
                    .is_some();
                if changed {
                    world.flush_block_updates();
                }
                Ok(i32::from(changed))
            }
            FabricEffect::CheckBlock(_) => Err(FAILED.create_without_context()),
        }
    }
}

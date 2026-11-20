use super::aot_plugins::{PilotLoader, metadata};
use pumpkin_command::{errors::error_types::LiteralCommandErrorType, node::CommandExecutorResult};
use pumpkin_core::{
    command::{
        argument_builder::{ArgumentBuilder, argument, command},
        argument_types::core::integer::IntegerArgumentType,
        context::command_context::CommandContext,
        node::CommandExecutor,
    },
    plugin::api::{Context, Plugin, PluginFuture},
    world::BlockFlags,
};
use pumpkin_data::{Block, statistic::CustomStatistic};
use pumpkin_hybrid_compat::{
    Result,
    aot::fabric_command::{
        FabricEffect, FabricStatistic, MAX_INTEGER_ARGUMENTS, PreparedFabricCommand,
        prepare_fabric_command,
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
    let module = prepare_fabric_command(&jar, cache)
        .map_err(|error| format!("AOT Fabric en {}: {error}", jar.display()))?;
    let info = &module.identity;
    let identity = metadata(&info.id, &info.version, "");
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
    let target = resolve(info.block.as_deref())?;
    let expected = resolve(info.expected_block.as_deref())?;
    Ok(PilotLoader::new(
        jar,
        vec![(module.module.clone(), module.cache_hit)],
        Arc::new(FabricCommand {
            module: Arc::new(module),
            target,
            expected,
        }),
        identity,
    ))
}

#[derive(Clone)]
struct FabricCommand {
    module: Arc<PreparedFabricCommand>,
    target: Option<&'static Block>,
    expected: Option<&'static Block>,
}

impl Plugin for FabricCommand {
    fn on_load(&self, context: Arc<Context>) -> PluginFuture<'_, std::result::Result<(), String>> {
        Box::pin(async move {
            let info = &self.module.identity;
            if context
                .server
                .command_dispatcher
                .load()
                .has_command(&info.command)
            {
                return Err(format!("El comando /{} ya está registrado", info.command));
            }
            let permission = format!("{}:command.{}", info.id, info.command);
            let default = match info.permission_level {
                0 => PermissionDefault::Allow,
                1 => PermissionDefault::Op(PermissionLvl::One),
                2 => PermissionDefault::Op(PermissionLvl::Two),
                3 => PermissionDefault::Op(PermissionLvl::Three),
                4 => PermissionDefault::Op(PermissionLvl::Four),
                _ => return Err("Nivel de permiso Fabric inválido".into()),
            };
            context.register_permission(Permission::new(&permission, "", default))?;
            let node = command(info.command.clone(), "");
            let executor = self.clone();
            let node = match info.arguments.split_last() {
                Some((last, parents)) => {
                    let child = argument(
                        last.name.clone(),
                        IntegerArgumentType::new(last.min, last.max),
                    )
                    .executes(executor);
                    let chain = parents.iter().rev().fold(child, |child, spec| {
                        argument(
                            spec.name.clone(),
                            IntegerArgumentType::new(spec.min, spec.max),
                        )
                        .then(child)
                    });
                    node.then(chain)
                }
                None => node.executes(executor),
            };
            context.register_command(node, permission);
            Ok(())
        })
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
                } else {
                    context.source.send_message(text);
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

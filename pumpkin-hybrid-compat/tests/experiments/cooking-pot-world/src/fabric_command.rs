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
};
use pumpkin_hybrid_compat::{
    Result,
    aot::fabric_command::{PreparedFabricCommand, prepare_fabric_command},
};
use pumpkin_util::{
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
    Ok(PilotLoader::new(
        jar,
        vec![(module.module.clone(), module.cache_hit)],
        Arc::new(FabricCommand(Arc::new(module))),
        identity,
    ))
}

struct FabricCommand(Arc<PreparedFabricCommand>);

impl Plugin for FabricCommand {
    fn on_load(&self, context: Arc<Context>) -> PluginFuture<'_, std::result::Result<(), String>> {
        Box::pin(async move {
            let info = &self.0.identity;
            if context
                .server
                .command_dispatcher
                .load()
                .has_command(&info.command)
            {
                return Err(format!("El comando /{} ya está registrado", info.command));
            }
            let permission = format!("{}:command.{}", info.id, info.command);
            context.register_permission(Permission::new(
                &permission,
                "",
                PermissionDefault::Allow,
            ))?;
            let node = command(info.command.clone(), "");
            let executor = FabricCommand(self.0.clone());
            let node = match &info.argument {
                Some(spec) => node.then(
                    argument(
                        spec.name.clone(),
                        IntegerArgumentType::new(spec.min, spec.max),
                    )
                    .executes(executor),
                ),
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
        let argument = self
            .0
            .identity
            .argument
            .as_ref()
            .map(|spec| IntegerArgumentType::get(context, &spec.name))
            .transpose()?;
        let (message, result) = self.0.run(argument).map_err(|error| {
            tracing::error!("{}: {error}", self.0.identity.command);
            FAILED.create_without_context()
        })?;
        context
            .source
            .send_message(TextComponent::text(message.into_owned()));
        Ok(result)
    }
}

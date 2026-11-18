use pumpkin_command::{errors::error_types::LiteralCommandErrorType, node::CommandExecutorResult};
use pumpkin_config::{LoadConfiguration, PumpkinConfig};
use pumpkin_core::{
    PumpkinServer,
    command::{
        argument_builder::{ArgumentBuilder, command},
        context::command_context::CommandContext,
        node::CommandExecutor,
    },
    data::VanillaData,
    plugin::{
        api::{Context, Plugin, PluginFuture, PluginMetadata},
        loader::{PluginLoadFuture, PluginLoader, PluginUnloadFuture},
    },
    stop_server,
};
use pumpkin_hybrid_compat::{
    Result as CompatResult,
    aot::{self, PreparedModule},
};
use pumpkin_util::{
    permission::{Permission, PermissionDefault},
    text::TextComponent,
};
use std::{
    env,
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::signal::unix::{SignalKind, signal};

const PLUGIN: &str = "hybrid-aot";
const PERMISSION: &str = "hybrid-aot:command.aotblockpos";
const DESCRIPTION: &str = "Calcula la posición de bloque con el método AOT de Teleport Commands.";

pub async fn run() -> CompatResult<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [jar] = args.as_slice() else {
        return Err("Uso: pumpkin-hybrid-host <jar-teleport-commands>".into());
    };
    let jar = Path::new(jar).canonicalize()?;
    if !jar
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("jar"))
    {
        return Err("El piloto necesita un archivo .jar de Teleport Commands".into());
    }
    let directory = env::current_dir()?;
    let config = PumpkinConfig::load(&directory);
    if !config.advanced.plugins.enabled {
        return Err("Activa los plugins de Pumpkin para arrancar el piloto AOT".into());
    }
    if config
        .advanced
        .plugins
        .overrides
        .get(PLUGIN)
        .is_some_and(|plugin| !plugin.enabled)
    {
        return Err(format!("El piloto {PLUGIN} está desactivado en pumpkin.toml").into());
    }

    let module = aot::prepare(&jar, &directory.join(".aot-cache"))
        .map_err(|error| format!("AOT en {}: {error}", jar.display()))?;
    let cache = if module.cache_hit {
        "reutilizado"
    } else {
        "compilado"
    };
    let module_path = module.module.clone();
    let loader = PilotLoader {
        jar: jar.clone(),
        module: Arc::new(module),
    };

    let _ = rustls::crypto::ring::default_provider().install_default();
    pumpkin_core::init_logger(&config.advanced);
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    tokio::spawn(async move {
        tokio::select! {
            _ = interrupt.recv() => stop_server(),
            _ = terminate.recv() => stop_server(),
        }
    });

    let server = PumpkinServer::new(
        config.basic,
        config.advanced,
        config.telemetry,
        VanillaData::load(),
        vec![Arc::new(loader)],
        true,
    )
    .await?;
    let manager = &server.server.plugin_manager;
    let activation = manager.try_load_plugin(&server.server, &jar).await;
    if activation.is_err() || !manager.is_plugin_active(PLUGIN) {
        server.server.stop();
        server.unload_plugins().await;
        server.server.shutdown().await;
        activation?;
        return Err("Pumpkin no pudo activar el módulo AOT".into());
    }
    tracing::info!("Módulo AOT {cache} en {}", module_path.display());
    tracing::info!("Pumpkin AOT listo");
    server.start().await;
    Ok(())
}

struct PilotLoader {
    jar: PathBuf,
    module: Arc<PreparedModule>,
}

impl PluginLoader for PilotLoader {
    fn can_load(&self, path: &Path) -> bool {
        path == self.jar
    }

    fn load<'a>(&'a self, _path: &'a Path) -> PluginLoadFuture<'a> {
        Box::pin(async move {
            let plugin: Arc<dyn Plugin> = Arc::new(Pilot(self.module.clone()));
            let metadata = PluginMetadata {
                name: PLUGIN.to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
                authors: Vec::new(),
                description: DESCRIPTION.to_owned(),
                dependencies: Vec::new(),
                permissions: Vec::new(),
            };
            Ok((plugin, metadata, Box::new(()) as _))
        })
    }

    fn unload(&self, _data: Box<dyn std::any::Any + Send + Sync>) -> PluginUnloadFuture<'_> {
        Box::pin(async { Ok(()) })
    }

    fn can_unload(&self) -> bool {
        true
    }

    fn binding_language(&self, _data: &(dyn std::any::Any + Send + Sync)) -> Option<String> {
        Some("AOT".to_owned())
    }
}

struct Pilot(Arc<PreparedModule>);

impl Plugin for Pilot {
    fn on_load(&self, context: Arc<Context>) -> PluginFuture<'_, Result<(), String>> {
        Box::pin(async move {
            if context
                .permission_manager
                .get_permission(PERMISSION)
                .is_none()
            {
                context.register_permission(Permission::new(
                    PERMISSION,
                    DESCRIPTION,
                    PermissionDefault::Allow,
                ))?;
            }
            context.register_command(
                command("aotblockpos", DESCRIPTION).executes(BlockPosition(self.0.clone())),
                PERMISSION,
            );
            Ok(())
        })
    }
}

struct BlockPosition(Arc<PreparedModule>);

impl CommandExecutor for BlockPosition {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        static FAILED: LiteralCommandErrorType =
            LiteralCommandErrorType::new("Falló el cálculo de posición del módulo AOT");
        let position = context.source.position;
        let result = self.0.invoke(Some([position.x, position.y, position.z]));
        let [x, y, z] = match result {
            Ok(Some(value)) => value,
            Ok(None) => return Err(FAILED.create_without_context()),
            Err(error) => {
                tracing::error!("Error de ejecución AOT: {error}");
                return Err(FAILED.create_without_context());
            }
        };
        context.source.send_feedback(
            TextComponent::text(format!("AOT BlockPos {x} {y} {z}")),
            false,
        );
        Ok(1)
    }
}

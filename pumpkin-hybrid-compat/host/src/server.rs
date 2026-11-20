use pumpkin_config::{LoadConfiguration, PumpkinConfig};
use pumpkin_core::{PumpkinServer, data::VanillaData, plugin::loader::PluginLoader, stop_server};
use pumpkin_hybrid_compat::Result as CompatResult;
use std::{
    env,
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::signal::unix::{SignalKind, signal};

use aot_plugins::{BukkitAnnouncements, PilotLoader};

pub async fn run() -> CompatResult<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    const USAGE: &str = "Uso: pumpkin-hybrid-host <jar-teleport-commands> [--bukkit <jar-bukkit>] [--command-blocker <jar-commandblocker>] [--clumps <jar-clumps>]";
    let (jar, options) = args.split_first().ok_or(USAGE)?;
    let jar = jar_path(Path::new(jar))?;
    let mut bukkit = None;
    let mut blocker = None;
    let mut clumps = None;
    for pair in options.chunks(2) {
        let [flag, path] = pair else {
            return Err(USAGE.into());
        };
        if flag == "--bukkit" && bukkit.is_none() {
            bukkit = Some(jar_path(Path::new(path))?);
        } else if flag == "--command-blocker" && blocker.is_none() {
            blocker = Some(jar_path(Path::new(path))?);
        } else if flag == "--clumps" && clumps.is_none() {
            if !cfg!(pumpkin_clumps_bridge) {
                return Err(
                    "Para --clumps usa el host generado con tools/build-clumps-host.sh".into(),
                );
            }
            clumps = Some(jar_path(Path::new(path))?);
        } else {
            return Err(USAGE.into());
        }
    }
    let directory = env::current_dir()?;
    let config = PumpkinConfig::load(&directory);
    if !config.advanced.plugins.enabled {
        return Err("Activa los plugins de Pumpkin para arrancar el piloto AOT".into());
    }
    let cache_dir = directory.join(".aot-cache");
    let announcements = Arc::new(BukkitAnnouncements::default());
    let has_bukkit = bukkit.is_some();
    let bukkit = bukkit
        .map(|jar| PilotLoader::bukkit(jar, &cache_dir, &announcements))
        .transpose()?;
    let names = [
        Some(teleport_commands::NAME),
        bukkit.as_ref().map(PilotLoader::name),
        blocker.as_ref().map(|_| command_blocker::NAME),
        clumps.as_ref().map(|_| "Clumps"),
    ];
    for name in names.into_iter().flatten() {
        if config
            .advanced
            .plugins
            .overrides
            .get(name)
            .is_some_and(|plugin| !plugin.enabled)
        {
            return Err(format!("El piloto {name} está desactivado en pumpkin.toml").into());
        }
    }

    let mut loaders = vec![Arc::new(teleport_commands::loader(
        jar,
        &cache_dir,
        &config.basic.get_world_path(),
    )?)];
    if let Some(bukkit) = bukkit {
        loaders.push(Arc::new(bukkit));
    }

    if let Some(jar) = blocker {
        loaders.push(Arc::new(PilotLoader::command_blocker(jar, &cache_dir)?));
    }

    let _ = rustls::crypto::ring::default_provider().install_default();
    pumpkin_core::init_logger(&config.advanced);
    #[cfg(pumpkin_clumps_bridge)]
    if let Some(jar) = clumps {
        clumps::install(&jar, &cache_dir)
            .map_err(|error| format!("Clumps AOT en {}: {error}", jar.display()))?;
    }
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
        loaders
            .iter()
            .cloned()
            .map(|loader| loader as Arc<dyn PluginLoader>)
            .collect(),
        true,
    )
    .await?;
    if has_bukkit {
        announcements.register(&server.server);
    }
    for loader in loaders {
        loader.activate(&server).await?;
    }
    tracing::info!("Pumpkin AOT listo");
    server.start().await;
    Ok(())
}

fn jar_path(path: &Path) -> CompatResult<PathBuf> {
    let path = path.canonicalize()?;
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("jar"))
    {
        return Err(format!("Se esperaba un archivo .jar: {}", path.display()).into());
    }
    Ok(path)
}

mod aot_plugins;
#[cfg(pumpkin_clumps_bridge)]
mod clumps;
mod command_blocker;
mod teleport_commands;

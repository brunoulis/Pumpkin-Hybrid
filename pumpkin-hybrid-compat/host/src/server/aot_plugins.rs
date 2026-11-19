use pumpkin_core::{
    PumpkinServer,
    plugin::{
        BoxFuture, EventHandler,
        api::{
            Context, EventPriority, Plugin, PluginFuture, PluginMetadata,
            player::{player_join::PlayerJoinEvent, player_leave::PlayerLeaveEvent},
        },
        loader::{LoaderError, PluginLoadFuture, PluginLoader, PluginUnloadFuture},
    },
    server::Server,
};
use pumpkin_hybrid_compat::{
    Result as CompatResult,
    aot::{BukkitAnnouncement, BukkitEvent, BukkitPriority, PreparedBukkit, prepare_bukkit},
};
use pumpkin_util::text::TextComponent;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub(super) fn metadata(name: &str, version: &str, description: &str) -> PluginMetadata {
    PluginMetadata {
        name: name.to_owned(),
        version: version.to_owned(),
        authors: Vec::new(),
        description: description.to_owned(),
        dependencies: Vec::new(),
        permissions: Vec::new(),
    }
}

pub(super) struct PilotLoader {
    jar: PathBuf,
    modules: Vec<(PathBuf, bool)>,
    instance: Arc<dyn Plugin>,
    metadata: PluginMetadata,
    claimed: Arc<AtomicBool>,
}

impl PilotLoader {
    pub(super) fn new(
        jar: PathBuf,
        modules: Vec<(PathBuf, bool)>,
        instance: Arc<dyn Plugin>,
        metadata: PluginMetadata,
    ) -> Self {
        Self {
            jar,
            modules,
            instance,
            metadata,
            claimed: Arc::default(),
        }
    }

    pub(super) fn bukkit(jar: PathBuf, cache: &Path) -> CompatResult<Self> {
        let module = prepare_bukkit(&jar, cache)
            .map_err(|error| format!("AOT Bukkit en {}: {error}", jar.display()))?;
        let descriptor = &module.descriptor;
        let mut identity = metadata(
            &descriptor.name,
            &descriptor.version,
            &descriptor.description,
        );
        identity.authors.clone_from(&descriptor.authors);
        Ok(Self::new(
            jar,
            vec![(module.module.clone(), module.cache_hit)],
            Arc::new(BukkitMessages(Arc::new(module))),
            identity,
        ))
    }

    pub(super) fn command_blocker(jar: PathBuf, cache: &Path) -> CompatResult<Self> {
        use super::command_blocker::{CommandBlocker, NAME};

        let plugin = CommandBlocker::prepare(&jar, cache)?;
        Ok(Self::new(
            jar,
            vec![(plugin.module.module.clone(), plugin.module.cache_hit)],
            Arc::new(plugin),
            metadata(NAME, "1.7.2", "Filter player commands."),
        ))
    }

    pub(super) fn name(&self) -> &str {
        &self.metadata.name
    }

    pub(super) async fn activate(&self, app: &PumpkinServer) -> CompatResult<()> {
        let manager = &app.server.plugin_manager;
        let activation = manager.try_load_plugin(&app.server, &self.jar).await;
        let name = &self.metadata.name;
        if activation.is_err() || !manager.is_plugin_active(name) {
            #[cfg(not(feature = "registry-draft"))]
            app.server.stop();
            #[cfg(feature = "registry-draft")]
            pumpkin_core::stop_server();
            app.unload_plugins().await;
            app.server.shutdown().await;
            activation?;
            return Err(format!("Pumpkin no pudo activar el módulo AOT {name}").into());
        }
        for (module, cache_hit) in &self.modules {
            let cache = if *cache_hit {
                "reutilizado"
            } else {
                "compilado"
            };
            tracing::info!("Módulo AOT {cache} en {} ({name})", module.display());
        }
        Ok(())
    }
}

struct LoadClaim(Arc<AtomicBool>);

impl Drop for LoadClaim {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl PluginLoader for PilotLoader {
    fn can_load(&self, path: &Path) -> bool {
        path == self.jar
    }

    fn load<'a>(&'a self, _path: &'a Path) -> PluginLoadFuture<'a> {
        Box::pin(async move {
            if self.claimed.swap(true, Ordering::AcqRel) {
                return Err(LoaderError::InitializationFailed(format!(
                    "{} ya está activo o en carga",
                    self.metadata.name
                )));
            }
            Ok((
                self.instance.clone(),
                self.metadata.clone(),
                Box::new(LoadClaim(self.claimed.clone())) as _,
            ))
        })
    }

    fn unload(&self, _data: Box<dyn std::any::Any + Send + Sync>) -> PluginUnloadFuture<'_> {
        Box::pin(async { Ok(()) })
    }

    fn can_unload(&self) -> bool {
        true
    }

    #[cfg(not(feature = "registry-draft"))]
    fn binding_language(&self, _data: &(dyn std::any::Any + Send + Sync)) -> Option<String> {
        Some("AOT".to_owned())
    }
}

struct BukkitMessages(Arc<PreparedBukkit>);

impl Plugin for BukkitMessages {
    fn on_load(&self, context: Arc<Context>) -> PluginFuture<'_, Result<(), String>> {
        Box::pin(async move {
            let callbacks = Arc::new(BukkitMessages(self.0.clone()));
            context.register_event::<PlayerJoinEvent, _>(
                callbacks.clone(),
                self.priority(BukkitEvent::Join),
                true,
            );
            context.register_event::<PlayerLeaveEvent, _>(
                callbacks,
                self.priority(BukkitEvent::Quit),
                true,
            );
            if let Some(message) = self.0.enable_log() {
                tracing::info!("[{}] {message}", self.0.descriptor.name);
            }
            Ok(())
        })
    }

    fn on_unload(&self, _context: Arc<Context>) -> PluginFuture<'_, Result<(), String>> {
        Box::pin(async move {
            if let Some(message) = self.0.disable_log() {
                tracing::info!("[{}] {message}", self.0.descriptor.name);
            }
            Ok(())
        })
    }
}

impl BukkitMessages {
    fn priority(&self, event: BukkitEvent) -> EventPriority {
        match self.0.priority(event) {
            BukkitPriority::Normal => EventPriority::Normal,
            BukkitPriority::Highest => EventPriority::Highest,
        }
    }

    fn update_announcement(
        &self,
        event: BukkitEvent,
        username: &str,
        message: &mut TextComponent,
        cancelled: &mut bool,
    ) {
        match self.0.announcement(event, username) {
            Ok(BukkitAnnouncement::Keep) => {}
            Ok(BukkitAnnouncement::Suppress) => *cancelled = true,
            Ok(BukkitAnnouncement::Replace(text)) => {
                *message = TextComponent::from_legacy_string(&text);
            }
            Err(error) => tracing::error!("Error de ejecución Bukkit AOT: {error}"),
        }
    }
}

impl EventHandler<PlayerJoinEvent> for BukkitMessages {
    fn handle_blocking<'a>(
        &'a self,
        _server: &'a Arc<Server>,
        event: &'a mut PlayerJoinEvent,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            self.update_announcement(
                BukkitEvent::Join,
                &event.player.gameprofile.name,
                &mut event.join_message,
                &mut event.cancelled,
            );
        })
    }
}

impl EventHandler<PlayerLeaveEvent> for BukkitMessages {
    fn handle_blocking<'a>(
        &'a self,
        _server: &'a Arc<Server>,
        event: &'a mut PlayerLeaveEvent,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            self.update_announcement(
                BukkitEvent::Quit,
                &event.player.gameprofile.name,
                &mut event.leave_message,
                &mut event.cancelled,
            );
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestPlugin;
    impl Plugin for TestPlugin {}

    #[tokio::test]
    async fn loader_claim_prevents_duplicate_activation_until_unload() {
        let loader = PilotLoader {
            jar: PathBuf::from("test.jar"),
            modules: Vec::new(),
            instance: Arc::new(TestPlugin),
            metadata: metadata("test", "1", ""),
            claimed: Arc::default(),
        };
        let (_, _, claim) = loader.load(&loader.jar).await.unwrap();
        assert!(loader.load(&loader.jar).await.is_err());
        loader.unload(claim).await.unwrap();
        assert!(loader.load(&loader.jar).await.is_ok());
    }
}

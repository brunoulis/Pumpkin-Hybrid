use super::aot_plugins::{PilotLoader, metadata};
use pumpkin_command::{errors::error_types::LiteralCommandErrorType, node::CommandExecutorResult};
use pumpkin_core::{
    command::{
        argument_builder::{ArgumentBuilder, command},
        context::command_context::CommandContext,
        node::CommandExecutor,
    },
    plugin::api::{Context, Plugin, PluginFuture},
};
use pumpkin_hybrid_compat::{
    Result as CompatResult,
    aot::{self, BlockSample, PreparedModule, PreparedSafePosition, PreparedWorldSpawn},
};
use pumpkin_util::{
    math::position::BlockPos,
    permission::{Permission, PermissionDefault},
    text::TextComponent,
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

pub(super) const NAME: &str = "hybrid-aot";
const PERMISSION: &str = "hybrid-aot:command.aotblockpos";
const DESCRIPTION: &str = "Calcula la posición de bloque con el método AOT de Teleport Commands.";
const SEARCH_PERMISSION: &str = "hybrid-aot:command.aotsafepos";
const SEARCH_DESCRIPTION: &str = "Busca una posición segura con Teleport Commands AOT.";

pub(super) fn loader(jar: PathBuf, cache: &Path, world: &Path) -> CompatResult<PilotLoader> {
    let module =
        aot::prepare(&jar, cache).map_err(|error| format!("AOT en {}: {error}", jar.display()))?;
    let search = aot::prepare_safe_position(&jar, cache)
        .map_err(|error| format!("Búsqueda AOT en {}: {error}", jar.display()))?;
    let world_spawn = aot::prepare_world_spawn(&jar, cache)
        .map_err(|error| format!("/worldspawn AOT en {}: {error}", jar.display()))?;
    let homes = aot::prepare_homes(&jar, cache)
        .map_err(|error| format!("/home AOT en {}: {error}", jar.display()))?;
    let home_module = (homes.module.clone(), homes.cache_hit);
    let position = Arc::new(module);
    let storage = homes::Homes::open(homes, position.clone(), world)?;
    Ok(PilotLoader::new(
        jar,
        vec![
            (position.module.clone(), position.cache_hit),
            (search.module.clone(), search.cache_hit),
            (world_spawn.module.clone(), world_spawn.cache_hit),
            home_module,
        ],
        Arc::new(Pilot {
            position,
            search: Arc::new(search),
            world_spawn: Arc::new(world_spawn),
            homes: Arc::new(storage),
        }),
        metadata(NAME, env!("CARGO_PKG_VERSION"), DESCRIPTION),
    ))
}

struct Pilot {
    position: Arc<PreparedModule>,
    search: Arc<PreparedSafePosition>,
    world_spawn: Arc<PreparedWorldSpawn>,
    homes: Arc<homes::Homes>,
}

impl Plugin for Pilot {
    fn on_load(&self, context: Arc<Context>) -> PluginFuture<'_, Result<(), String>> {
        Box::pin(async move {
            for (permission, description) in [
                (PERMISSION, DESCRIPTION),
                (SEARCH_PERMISSION, SEARCH_DESCRIPTION),
            ] {
                if context
                    .permission_manager
                    .get_permission(permission)
                    .is_none()
                {
                    context.register_permission(Permission::new(
                        permission,
                        description,
                        PermissionDefault::Allow,
                    ))?;
                }
            }
            context.register_command(
                command("aotblockpos", DESCRIPTION).executes(BlockPosition(self.position.clone())),
                PERMISSION,
            );
            context.register_command(
                command("aotsafepos", SEARCH_DESCRIPTION)
                    .executes(SafePosition(self.search.clone())),
                SEARCH_PERMISSION,
            );
            world_spawn::register(&context, self.world_spawn.clone(), self.search.clone())?;
            self.homes.register(&context)?;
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

struct SafePosition(Arc<PreparedSafePosition>);

impl CommandExecutor for SafePosition {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        static NO_WORLD: LiteralCommandErrorType =
            LiteralCommandErrorType::new("La búsqueda AOT necesita un mundo");
        static FAILED: LiteralCommandErrorType =
            LiteralCommandErrorType::new("No se pudo consultar el mundo para la búsqueda AOT");
        let world = context
            .source
            .world
            .as_ref()
            .ok_or_else(|| NO_WORLD.create_without_context())?;
        let origin = BlockPos::containing_vec(context.source.position).0;
        let result = self.0.find([origin.x, origin.y, origin.z], |position| {
            read_block(world, position)
        });
        let message = match result {
            Ok(Some([x, y, z])) => format!("AOT SafeBlockPos {x} {y} {z}"),
            Ok(None) => "AOT SafeBlockPos sin resultado".to_owned(),
            Err(error) => {
                tracing::debug!("Error de búsqueda AOT: {error}");
                return Err(FAILED.create_without_context());
            }
        };
        context
            .source
            .send_feedback(TextComponent::text(message), false);
        Ok(i32::from(result.is_ok_and(|pos| pos.is_some())))
    }
}

fn read_block(world: &pumpkin_core::world::World, [x, y, z]: [i32; 3]) -> Option<BlockSample> {
    let position = BlockPos::new(x, y, z);
    if !world.is_in_height_limit(y) {
        return Some(BlockSample {
            name: "void_air",
            collision_empty: true,
        });
    }
    let block = world.get_block_state_if_loaded(&position)?;
    let kind = pumpkin_data::Block::from_state_id(block.id);
    // shortcut: moving-piston geometry needs a world-aware vanilla collision query.
    if kind == &pumpkin_data::Block::MOVING_PISTON {
        return None;
    }
    Some(BlockSample {
        name: kind.name,
        collision_empty: block.collision_shapes.is_empty(),
    })
}

mod homes;
mod world_spawn;

use super::read_block;
use pumpkin_command::{
    argument_types::core::bool::BoolArgumentType, errors::error_types::LiteralCommandErrorType,
    node::CommandExecutorResult,
};
use pumpkin_core::{
    command::{
        argument_builder::{ArgumentBuilder, argument, command},
        context::command_context::CommandContext,
        node::CommandExecutor,
    },
    entity::EntityBase,
    plugin::api::Context,
    world::World,
};
use pumpkin_data::dimension::Dimension;
use pumpkin_hybrid_compat::aot::{PreparedSafePosition, PreparedWorldSpawn, WorldSpawnAction};
use pumpkin_util::{
    math::{position::BlockPos, vector3::Vector3},
    permission::{Permission, PermissionDefault},
    text::{TextComponent, click::ClickEvent, color::NamedColor},
};
use std::sync::Arc;

const DESCRIPTION: &str = "Teleports the player to the world spawn.";
const PERMISSION: &str = "hybrid-aot:command.worldspawn";
const SAFETY_ARGUMENT: &str = "Disable Safety";

pub fn register(
    context: &Context,
    plan: Arc<PreparedWorldSpawn>,
    search: Arc<PreparedSafePosition>,
) -> Result<(), String> {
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
        command(plan.literal().to_owned(), DESCRIPTION)
            .executes(WorldSpawn {
                plan: plan.clone(),
                search: search.clone(),
                has_argument: false,
            })
            .then(
                argument(SAFETY_ARGUMENT, BoolArgumentType).executes(WorldSpawn {
                    plan,
                    search,
                    has_argument: true,
                }),
            ),
        PERMISSION,
    );
    Ok(())
}

struct WorldSpawn {
    plan: Arc<PreparedWorldSpawn>,
    search: Arc<PreparedSafePosition>,
    has_argument: bool,
}

impl CommandExecutor for WorldSpawn {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        static NO_OVERWORLD: LiteralCommandErrorType =
            LiteralCommandErrorType::new("Overworld cannot be null!");
        static INVALID_DESTINATION: LiteralCommandErrorType =
            LiteralCommandErrorType::new("The world spawn destination is outside the world");
        static FAILED: LiteralCommandErrorType =
            LiteralCommandErrorType::new("Could not read a world spawn destination");
        let player = context.source.player_or_err()?;
        let force = self
            .has_argument
            .then(|| BoolArgumentType::get(context, SAFETY_ARGUMENT))
            .transpose()?;
        let world = context
            .server()
            .worlds
            .load()
            .iter()
            .find(|world| world.dimension.minecraft_name == Dimension::OVERWORLD.minecraft_name)
            .cloned()
            .ok_or_else(|| NO_OVERWORLD.create_without_context())?;
        let spawn = world.get_spawn_location().0.0;
        let current = BlockPos::containing_vec(player.position()).0;
        let entity = player.get_entity();
        let same_world = Arc::ptr_eq(&world, &entity.world.load());
        let action = self
            .plan
            .plan(
                force,
                same_world,
                [current.x, current.y, current.z],
                [spawn.x, spawn.y, spawn.z],
                |origin| {
                    self.search
                        .find(origin, |position| read_block(&world, position))
                },
            )
            .map_err(|error| {
                tracing::debug!("/worldspawn AOT: {error}");
                FAILED.create_without_context()
            })?;
        match action {
            WorldSpawnAction::AlreadyThere => player.send_system_message_raw(
                &TextComponent::text("Already at the worldspawn").color_named(NamedColor::Aqua),
                true,
            ),
            WorldSpawnAction::NoSafeLocation => player.send_system_message(
                &TextComponent::text("No safe location has been found!")
                    .color_named(NamedColor::Red)
                    .bold()
                    .add_child(TextComponent::text(
                        "\nTeleport anyways? (Warning, you might die!)\n",
                    ))
                    .add_child(
                        TextComponent::text("[Force teleport]")
                            .color_named(NamedColor::DarkAqua)
                            .bold()
                            .click_event(ClickEvent::RunCommand {
                                command: format!("/{} true", self.plan.literal()).into(),
                            }),
                    ),
            ),
            WorldSpawnAction::Teleport([x, y, z]) => {
                let destination = Vector3::new(x, y, z);
                if !World::is_valid(BlockPos::containing_vec(destination)) {
                    return Err(INVALID_DESTINATION.create_without_context());
                }
                player
                    .send_system_message_raw(&TextComponent::text("Going to the worldspawn"), true);
                player.teleport(
                    destination,
                    Some(entity.yaw.load()),
                    Some(entity.pitch.load()),
                    world,
                );
            }
        }
        Ok(0)
    }
}

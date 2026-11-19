mod store;

use pumpkin_command::{
    argument_types::core::string::StringArgumentType, errors::error_types::LiteralCommandErrorType,
    node::CommandExecutorResult,
};
use pumpkin_core::{
    command::{
        argument_builder::{ArgumentBuilder, argument, command},
        context::command_context::CommandContext,
        node::CommandExecutor,
    },
    entity::{EntityBase, player::Player},
    plugin::api::Context,
    server::Server,
    world::World,
};
use pumpkin_hybrid_compat::{
    Result,
    aot::{PreparedHomes, PreparedModule},
};
use pumpkin_util::{
    math::{position::BlockPos, vector3::Vector3},
    permission::{Permission, PermissionDefault},
    text::{TextComponent, color::NamedColor},
};
use std::{
    path::Path,
    sync::{Arc, Mutex},
};
use store::{Home, Lookup, Store};
use tokio::sync::oneshot;

const SET_PERMISSION: &str = "hybrid-aot:command.sethome";
const GO_PERMISSION: &str = "hybrid-aot:command.home";
const SET_DESCRIPTION: &str = "Saves a named home.";
const GO_DESCRIPTION: &str = "Teleports to a saved home.";
const NAME: &str = "name";

pub struct Homes {
    module: PreparedHomes,
    rounding: Arc<PreparedModule>,
    storage: Store,
    tail: Mutex<Option<oneshot::Receiver<()>>>,
}

impl Homes {
    pub fn open(
        module: PreparedHomes,
        rounding: Arc<PreparedModule>,
        world: &Path,
    ) -> Result<Self> {
        Ok(Self {
            module,
            rounding,
            storage: Store::open(world)?,
            tail: Mutex::default(),
        })
    }

    pub fn register(self: &Arc<Self>, context: &Context) -> std::result::Result<(), String> {
        for (node, description) in [
            (SET_PERMISSION, SET_DESCRIPTION),
            (GO_PERMISSION, GO_DESCRIPTION),
        ] {
            if context.permission_manager.get_permission(node).is_none() {
                context.register_permission(Permission::new(
                    node,
                    description,
                    PermissionDefault::Allow,
                ))?;
            }
        }
        let [set, go] = self.module.literals();
        context.register_command(
            command(set.to_owned(), SET_DESCRIPTION).then(
                argument(NAME, StringArgumentType::QuotablePhrase).executes(SetHome(self.clone())),
            ),
            SET_PERMISSION,
        );
        context.register_command(
            command(go.to_owned(), GO_DESCRIPTION)
                .executes(GoHome {
                    homes: self.clone(),
                    named: false,
                })
                .then(
                    argument(NAME, StringArgumentType::QuotablePhrase).executes(GoHome {
                        homes: self.clone(),
                        named: true,
                    }),
                ),
            GO_PERMISSION,
        );
        Ok(())
    }

    fn enqueue(&self, server: &Server, job: impl Future<Output = ()> + Send + 'static) {
        let (done, pending) = oneshot::channel();
        let previous = self
            .tail
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .replace(pending);
        server.spawn_task(async move {
            // The sender also releases the next command if this task fails.
            let _done = done;
            if let Some(previous) = previous {
                let _ = previous.await;
            }
            job.await;
        });
    }
}

struct SetHome(Arc<Homes>);

impl CommandExecutor for SetHome {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        static FAILED: LiteralCommandErrorType =
            LiteralCommandErrorType::new("An error occurred while setting the Home!");
        let player = context.source.player_or_err()?;
        let name = StringArgumentType::get(context, NAME)?.to_lowercase();
        let position = player.position();
        let coordinates = self
            .0
            .rounding
            .invoke(Some([position.x, position.y, position.z]))
            .map_err(|error| {
                tracing::error!("/sethome AOT: {error}");
                FAILED.create_without_context()
            })?
            .ok_or_else(|| FAILED.create_without_context())?;
        let world = player.world();
        if !unique_world(context.server(), world.dimension.minecraft_name)
            .is_some_and(|candidate| Arc::ptr_eq(&candidate, &world))
        {
            static AMBIGUOUS: LiteralCommandErrorType =
                LiteralCommandErrorType::new("The home dimension does not identify a unique world");
            return Err(AMBIGUOUS.create_without_context());
        }
        let home = Home::new(
            name,
            coordinates,
            world.dimension.minecraft_name.to_string(),
        );
        let identity = player.gameprofile.id;
        let player = world
            .get_player_by_uuid(identity)
            .ok_or_else(|| FAILED.create_without_context())?;
        let homes = self.0.clone();
        self.0.enqueue(context.server(), async move {
            let result = tokio::task::spawn_blocking(move || {
                homes
                    .storage
                    .add(&identity.to_string(), home, |count| {
                        homes.module.becomes_default(count)
                    })
                    .map_err(|error| error.to_string())
            })
            .await;
            let message = match result {
                Ok(Ok(true)) => TextComponent::text("Home has been set"),
                Ok(Ok(false)) => {
                    TextComponent::text("Home already exists!").color_named(NamedColor::Red)
                }
                other => {
                    tracing::error!("/sethome AOT: {other:?}");
                    TextComponent::text("An error occurred while setting the Home!")
                        .color_named(NamedColor::Red)
                }
            };
            player.send_system_message_raw(&message, true);
        });
        Ok(0)
    }
}

struct GoHome {
    homes: Arc<Homes>,
    named: bool,
}

impl CommandExecutor for GoHome {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        static FAILED: LiteralCommandErrorType =
            LiteralCommandErrorType::new("An error occurred while going to the Home!");
        let player = context.source.player_or_err()?;
        let name = if self.named {
            StringArgumentType::get(context, NAME)?.to_lowercase()
        } else {
            String::new()
        };
        let identity = player.gameprofile.id;
        let player = player
            .world()
            .get_player_by_uuid(identity)
            .ok_or_else(|| FAILED.create_without_context())?;
        let server = context.server().clone();
        let homes = self.homes.clone();
        self.homes.enqueue(context.server(), async move {
            if server
                .get_player_by_uuid(identity)
                .is_some_and(|active| Arc::ptr_eq(&active, &player))
            {
                go_home(&homes, &server, &player, &name).await;
            }
        });
        Ok(0)
    }
}

fn unique_world(server: &Server, dimension: &str) -> Option<Arc<World>> {
    let worlds = server.worlds.load();
    let mut matches = worlds
        .iter()
        .filter(|world| world.dimension.minecraft_name == dimension);
    let world = matches.next()?;
    matches.next().is_none().then(|| world.clone())
}

async fn go_home(homes: &Homes, server: &Server, player: &Arc<Player>, name: &str) {
    let message = |text, color| {
        player.send_system_message_raw(&TextComponent::text(text).color_named(color), true)
    };
    let home = match homes
        .storage
        .lookup(&player.gameprofile.id.to_string(), name)
    {
        Ok(Lookup::Found(home)) => home,
        Ok(Lookup::NoPlayer) => return message("You have no homes!", NamedColor::Aqua),
        Ok(Lookup::NoDefault) => return message("No default home set!", NamedColor::Aqua),
        Ok(Lookup::NotFound) => return message("Home was not found!", NamedColor::Aqua),
        Err(error) => {
            tracing::error!("/home AOT: {error}");
            return message(
                "An error occurred while going to the Home!",
                NamedColor::Red,
            );
        }
    };
    let Some(world) = unique_world(server, &home.world) else {
        return message(
            "The home dimension does not identify a unique world",
            NamedColor::Red,
        );
    };
    if !World::is_valid(BlockPos::new(home.x, home.y, home.z)) {
        return message(
            "An error occurred while going to the Home!",
            NamedColor::Red,
        );
    }
    let current = BlockPos::containing_vec(player.position()).0;
    let same_world = Arc::ptr_eq(&world, &player.world());
    let destination = homes.module.destination(
        same_world,
        [current.x, current.y, current.z],
        [home.x, home.y, home.z],
    );
    if let Some([x, y, z]) = destination {
        let entity = player.get_entity();
        player.send_system_message_raw(&TextComponent::text("Going Home"), true);
        let position = Vector3::new(x, y, z);
        let yaw = Some(entity.yaw.load());
        let pitch = Some(entity.pitch.load());
        if same_world {
            player.teleport(position, yaw, pitch, world);
        } else {
            player.teleport_world(world, position, yaw, pitch).await;
        }
    } else {
        message("Already Home", NamedColor::Aqua);
    }
}

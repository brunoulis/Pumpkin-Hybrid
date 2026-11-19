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
use pumpkin_data::{item::Item, item_stack::ItemStack};
use pumpkin_hybrid_compat::{
    Result,
    aot::random_item::{
        COMMAND, JavaRandom, MAX_DRAWS, MAX_STACK, PreparedRandomItem, prepare_random_item,
    },
};
use pumpkin_util::{
    PermissionLvl,
    permission::{Permission, PermissionDefault},
};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

const NAME: &str = "randomitem";
const PERMISSION: &str = "randomitem:command.get_random_item";
const DESCRIPTION: &str = "Give random items to the player.";

pub(super) fn loader(jar: PathBuf, cache: &Path) -> Result<PilotLoader> {
    let module = prepare_random_item(&jar, cache)?;
    let modules = vec![(module.module.clone(), module.cache_hit)];
    let items = (0..Item::vanilla_count())
        .filter_map(Item::from_vanilla_id)
        .filter(|item| item.id != Item::AIR.id)
        .collect::<Vec<_>>();
    let limits = items
        .iter()
        .map(|item| ItemStack::new(1, item).get_max_stack_size())
        .collect();
    let instance = RandomItems {
        module,
        items,
        limits,
        rng: Mutex::new(JavaRandom::seeded(rand::random())),
    };
    Ok(PilotLoader::new(
        jar,
        modules,
        Arc::new(RandomItemsPlugin(Arc::new(instance))),
        metadata(NAME, "1.1", DESCRIPTION),
    ))
}

struct RandomItemsPlugin(Arc<RandomItems>);

impl Plugin for RandomItemsPlugin {
    fn on_load(&self, context: Arc<Context>) -> PluginFuture<'_, std::result::Result<(), String>> {
        Box::pin(async move {
            context.register_permission(Permission::new(
                PERMISSION,
                DESCRIPTION,
                PermissionDefault::Op(PermissionLvl::Two),
            ))?;
            let mut node = command(COMMAND, DESCRIPTION)
                .executes(RandomCommand(self.0.clone(), Arguments::None))
                .then(
                    argument("count", IntegerArgumentType::new(1, MAX_DRAWS.into()))
                        .executes(RandomCommand(self.0.clone(), Arguments::Count))
                        .then(
                            argument("maxStack", IntegerArgumentType::new(1, MAX_STACK.into()))
                                .executes(RandomCommand(self.0.clone(), Arguments::Both)),
                        ),
                )
                .build();
            node.meta.preserve_case = true;
            context.register_command(node, PERMISSION);
            Ok(())
        })
    }
}

struct RandomItems {
    module: PreparedRandomItem,
    items: Vec<&'static Item>,
    limits: Vec<u8>,
    rng: Mutex<JavaRandom>,
}

enum Arguments {
    None,
    Count,
    Both,
}

struct RandomCommand(Arc<RandomItems>, Arguments);

impl CommandExecutor for RandomCommand {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        static FAILED: LiteralCommandErrorType =
            LiteralCommandErrorType::new("Falló la selección de objetos aleatorios");
        let player = context.source.player_or_err()?;
        let count = if matches!(self.1, Arguments::None) {
            1
        } else {
            IntegerArgumentType::get(context, "count")? as u8
        };
        let max = if matches!(self.1, Arguments::Both) {
            IntegerArgumentType::get(context, "maxStack")? as u8
        } else {
            1
        };
        let items = &self.0;
        let draws = items
            .module
            .draw(
                &mut items
                    .rng
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner),
                &items.limits,
                count,
                max,
            )
            .map_err(|error| {
                tracing::error!("Error AOT de Random Items Command: {error}");
                FAILED.create_without_context()
            })?;
        if draws.is_empty() {
            return Ok(0);
        }
        for [item, count] in draws {
            let mut stack = ItemStack::new(count as u8, items.items[item as usize]);
            player.inventory().insert_stack_anywhere(&mut stack);
            if !stack.is_empty() {
                player.drop_item(stack);
            }
        }
        Ok(1)
    }
}

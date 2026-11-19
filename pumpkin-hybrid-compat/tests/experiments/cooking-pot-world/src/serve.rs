use pumpkin_config::PumpkinConfig;
use pumpkin_core::block::entities::dynamic_block_entity_ids;
use pumpkin_core::data::VanillaData;
use pumpkin_core::plugin::loader::PluginLoader;
use pumpkin_core::world::BlockFlags;
use pumpkin_core::{PumpkinServer, net::java::install_fabric_registry_payload};
use pumpkin_data::block_properties::BLOCK_ENTITY_TYPES;
use pumpkin_data::{Block, BlockId};
use pumpkin_data::{data_component::DataComponent, item::Item};
use pumpkin_hybrid_compat::{
    Result,
    fabric_sync::{Registry, encode},
};
use pumpkin_nbt::NbtCompound;
use pumpkin_util::math::position::BlockPos;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use super::{
    add_pot, aot_plugins::PilotLoader, fixture_stack, load_test_chunk, place_pot, write_fixture_pot,
};

pub struct Extensions {
    pub bukkit: Option<PathBuf>,
    pub clumps: Option<PathBuf>,
    pub blocker: Option<PathBuf>,
    pub teleport: Option<PathBuf>,
    pub generator: Option<PathBuf>,
}

pub async fn run(
    mut config: PumpkinConfig,
    block: &'static Block,
    generator: Option<&'static Block>,
    extensions: Extensions,
    port: u16,
    reload: bool,
) -> Result<()> {
    let check_enabled = |name: &str| {
        if !config.advanced.plugins.enabled
            || config
                .advanced
                .plugins
                .overrides
                .get(name)
                .is_some_and(|plugin| !plugin.enabled)
        {
            Err(format!("El piloto {name} está desactivado en pumpkin.toml"))
        } else {
            Ok(())
        }
    };
    let cache = Path::new(".aot-cache");
    let mut loaders = Vec::new();
    if let Some(jar) = extensions.generator {
        let loader = super::reborn_payload::loader(jar.canonicalize()?);
        check_enabled(loader.name())?;
        loaders.push(Arc::new(loader));
    }
    if let Some(jar) = extensions.bukkit {
        let loader = PilotLoader::bukkit(jar.canonicalize()?, cache)?;
        check_enabled(loader.name())?;
        loaders.push(Arc::new(loader));
    }
    if let Some(jar) = extensions.blocker {
        check_enabled(super::command_blocker::NAME)?;
        loaders.push(Arc::new(PilotLoader::command_blocker(
            jar.canonicalize()?,
            cache,
        )?));
    }
    if let Some(jar) = extensions.teleport {
        use super::teleport_commands;

        check_enabled(teleport_commands::NAME)?;
        loaders.push(Arc::new(teleport_commands::loader(
            jar.canonicalize()?,
            cache,
            &config.basic.get_world_path(),
        )?));
    }
    if let Some(jar) = extensions.clumps {
        check_enabled("Clumps")?;
        super::clumps::install(&jar, cache)?;
    }
    let payload = registry_payload(generator.is_some())?;
    println!(
        "Fabric registry payload from Pumpkin ({} bytes)",
        payload.len()
    );
    install_fabric_registry_payload(payload.into_boxed_slice())?;

    // This test instance only accepts local Java clients.
    config.advanced.networking.java.enabled = true;
    config.advanced.networking.java.address = ([127, 0, 0, 1], port).into();
    config.advanced.networking.java.online_mode = false;
    config.advanced.networking.java.encryption = false;
    config.advanced.networking.bedrock.enabled = false;
    config.advanced.networking.query.enabled = false;
    config.advanced.networking.lan_broadcast.enabled = false;
    config.advanced.networking.management.enabled = false;
    config.telemetry.enabled = false;
    let app = PumpkinServer::new(
        config.basic,
        config.advanced,
        config.telemetry,
        VanillaData::load(),
        loaders
            .iter()
            .cloned()
            .map(|loader| loader as Arc<dyn PluginLoader>)
            .collect(),
    )
    .await?;
    for loader in loaders {
        loader.activate(&app).await?;
    }
    let world = load_test_chunk(&app.server).await;
    if !reload {
        for x in 0..=5 {
            for z in 2..=5 {
                world.set_block_state(
                    &BlockPos::new(x, 149, z),
                    Block::STONE.default_state.id,
                    BlockFlags::NOTIFY_ALL,
                );
            }
        }
        add_pot(&world, block, 1, true, 99);
        add_pot(&world, block, 3, false, 9);
        let pos = place_pot(&world, block, 5, false);
        let mut inventory = NbtCompound::new();
        inventory.put_list(
            "Items",
            vec![
                fixture_stack(0, "farmersdelight:rice", 62),
                fixture_stack(6, "farmersdelight:cooked_rice", 1),
                fixture_stack(7, "minecraft:bowl", 62),
                fixture_stack(8, "farmersdelight:cooked_rice", 2),
            ],
        );
        let mut container = NbtCompound::new();
        container.put_string("id", "minecraft:glass_bottle".into());
        container.put_int("count", 1);
        let mut nbt = NbtCompound::new();
        nbt.put_compound("Inventory", inventory);
        nbt.put_compound("Container", container);
        write_fixture_pot(&world, pos, nbt);
        if let Some(generator) = generator {
            super::generator::seed(&world, generator);
            super::energy::seed(&world, generator);
            super::cable::seed_lines(&world, generator);
        }
    }
    println!("FABRIC_EXPERIMENT_READY");
    app.start().await;
    Ok(())
}

fn registry_payload(has_generator: bool) -> Result<Vec<u8>> {
    let blocks: Vec<_> = (0..Block::vanilla_block_count())
        .filter_map(BlockId::new)
        .map(Block::from_id)
        .chain(Block::dynamic_blocks())
        .map(|block| (block.resource_location(), block.id.as_u16()))
        .collect();
    let block_ids: Vec<_> = blocks.iter().map(|(key, id)| (key.as_ref(), *id)).collect();
    let items: Vec<_> = (0..Item::vanilla_count())
        .filter_map(Item::from_vanilla_id)
        .chain(Item::dynamic_items())
        .map(|item| (item.resource_location(), item.id))
        .collect();
    let item_ids: Vec<_> = items.iter().map(|(key, id)| (key.as_ref(), *id)).collect();
    let vanilla_types: Vec<_> = BLOCK_ENTITY_TYPES
        .iter()
        .map(|name| format!("minecraft:{name}"))
        .collect();
    let mut block_entity_ids: Vec<_> = vanilla_types
        .iter()
        .enumerate()
        .map(|(id, key)| (key.as_str(), id as u16))
        .collect();
    for (key, id) in dynamic_block_entity_ids() {
        block_entity_ids.push((key, id));
    }
    let mut registries = vec![
        Registry {
            key: "minecraft:block",
            optional: false,
            entries: &block_ids,
        },
        Registry {
            key: "minecraft:item",
            optional: false,
            entries: &item_ids,
        },
        Registry {
            key: "minecraft:block_entity_type",
            optional: false,
            entries: &block_entity_ids,
        },
    ];
    let component_ids: Vec<_> = (0..=DataComponent::CookingPotContainer.to_id())
        .filter_map(DataComponent::try_from_id)
        .filter(|component| has_generator || *component != DataComponent::TeamRebornEnergy)
        .map(|component| (component.to_name(), u16::from(component.to_id())))
        .collect();
    registries.push(Registry {
        key: "minecraft:data_component_type",
        optional: false,
        entries: &component_ids,
    });
    encode(&registries)
}

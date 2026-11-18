use pumpkin_config::PumpkinConfig;
use pumpkin_core::data::VanillaData;
use pumpkin_core::{PumpkinServer, net::java::install_fabric_registry_payload};
use pumpkin_data::item::Item;
use pumpkin_data::{Block, BlockId};
use pumpkin_hybrid_compat::{
    Result,
    fabric_sync::{Registry, encode},
};

use super::{add_pot, load_test_chunk};

pub async fn run(mut config: PumpkinConfig, block: &'static Block, port: u16) -> Result<()> {
    let payload = registry_payload()?;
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
        Vec::new(),
    )
    .await?;
    let world = load_test_chunk(&app.server).await;
    add_pot(&world, block, 1, true, 99);
    add_pot(&world, block, 3, false, 9);
    println!("FABRIC_EXPERIMENT_READY");
    app.start().await;
    Ok(())
}

fn registry_payload() -> Result<Vec<u8>> {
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
    encode(&[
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
    ])
}

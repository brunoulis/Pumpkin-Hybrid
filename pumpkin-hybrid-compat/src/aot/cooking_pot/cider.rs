use super::{at, bytecode, digest, instructions};
use crate::{Result, jar_reader::JarReader};
use cafebabe::bytecode::Opcode;
use std::path::Path;
use zip::ZipArchive;

const MOD_ITEMS: &str = "vectorwing/farmersdelight/common/registry/ModItems.class";
const CONSUMABLES: &str = "vectorwing/farmersdelight/common/FoodValues$ConsumableValues.class";

pub struct AppleCider {
    pub stack_size: u8,
    pub absorption_ticks: i32,
}

impl AppleCider {
    pub const KEY: &str = "farmersdelight:apple_cider";
    pub const CONTAINER: &str = "minecraft:glass_bottle";

    pub fn load(jar: &Path) -> Result<Self> {
        let mut archive = ZipArchive::new(JarReader::open(jar)?)?;
        // Keep the item factory and its finishUsingItem contract pinned while registering
        // the Java item's known components through Pumpkin's item API.
        for (entry, expected) in [
            (
                "vectorwing/farmersdelight/common/FoodValues.class",
                "0c1ac1a5df58ef260001021a91d7b5cd6ccdba84e4265d44fb4ab50ee01a54f7",
            ),
            (
                "vectorwing/farmersdelight/common/item/ConsumableItem.class",
                "6660197f23ebee3e7ae5c1be66ad85cff2af1f2faa7d3b321a4b73657026be6a",
            ),
        ] {
            read_pinned(&mut archive, entry, expected)?;
        }
        let items = read_pinned(
            &mut archive,
            MOD_ITEMS,
            "fa839c55a00686d97fababab76bcad6e403659929373e6f98b4c7855947e0796",
        )?;
        let items = cafebabe::parse_class(&items)?;
        let drink = instructions(
            &items,
            "drinkItem",
            "(Lnet/minecraft/world/item/component/Consumable;)Lnet/minecraft/world/item/Item$Properties;",
        )?;
        let Some(Opcode::Bipush(stack_size @ 1..=99)) = at(drink, 30) else {
            return Err(format!("{MOD_ITEMS}: límite de pila incompatible en drinkItem").into());
        };
        let consumables = read_pinned(
            &mut archive,
            CONSUMABLES,
            "695fb788b8340a9e6463ea522bcd5c869ff1931214825305bd37ac9d830170e9",
        )?;
        let consumables = cafebabe::parse_class(&consumables)?;
        let init = instructions(&consumables, "<clinit>", "()V")?;
        let Some(Opcode::Sipush(ticks @ 1..)) = at(init, 277) else {
            return Err(format!("{CONSUMABLES}: duración de absorción incompatible").into());
        };
        Ok(Self {
            stack_size: *stack_size as u8,
            absorption_ticks: i32::from(*ticks),
        })
    }
}

fn read_pinned(
    archive: &mut ZipArchive<JarReader>,
    entry: &str,
    expected: &str,
) -> Result<Vec<u8>> {
    let bytes = bytecode::read_entry(archive, entry, 128 * 1024)?;
    if digest(bytes.as_slice())? != expected {
        return Err(
            format!("{entry}: definición de la sidra fuera del perfil Farmer’s Delight").into(),
        );
    }
    Ok(bytes)
}

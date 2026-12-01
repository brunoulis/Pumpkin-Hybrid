//! NeoForge's and Forge's `DeferredRegister`: a mod lists what it adds to a registry with the
//! supplier that makes each entry, and FML makes them all at its `RegisterEvent`, after the
//! `@Mod` constructors and before the server starts. The host keeps each register and its
//! entries, and `register_all` makes them in vanilla's registry order: the blocks first, then the
//! items. A block is a `Block` built from `BlockBehaviour.Properties`, which the host models as
//! the values Pumpkin's dynamic registry takes; an item of a block is its block's. The holder a
//! mod keeps answers `get` with the registered object.
// shortcut: registers of other registries (creative tabs, block entities, entities) are kept but
// not made; upgrade them as a mod needs one on the server.

use super::{Object, add, argument, constant, warn};
use pumpkin_data::Block;
use pumpkin_hybrid_compat::aot::{
    fabric_content::{ContentBlock, ContentItem, FabricContent, MAP_COLORS},
    general_runtime::{GeneralModule, read_string, retain},
};
use std::{
    path::PathBuf,
    sync::{Mutex, PoisonError},
};

/// A register: its mod, its registry and its entries in registration order.
struct Register {
    modid: String,
    registry: &'static str,
    entries: Vec<Entry>,
    /// Whether the mod handed it its bus (`register(IEventBus)`), which makes FML fill it.
    active: bool,
}

/// What makes an entry.
enum Factory {
    /// `registerBlock(name, function, properties)`: the function of the properties.
    Block { function: i64, properties: Option<i64> },
    /// `registerSimpleBlockItem`: the item of a block entry, by its register and index.
    BlockItem { block: (usize, usize) },
    /// `register(name, supplier)`, made only for the registries the host models.
    Supplier(i64),
}

struct Entry {
    name: String,
    factory: Factory,
    /// The registered object, once made.
    made: Option<Made>,
}

#[derive(Clone, Copy)]
enum Made {
    Block(&'static Block),
}

static REGISTERS: Mutex<Vec<Register>> = Mutex::new(Vec::new());

/// `BlockBehaviour.Properties`, as Pumpkin's registration takes them.
#[derive(Clone)]
pub(super) struct Properties {
    hardness: f32,
    blast_resistance: f32,
    requires_correct_tool: bool,
    sound_type: String,
    map_color: u8,
    instrument: String,
    luminance: Option<i64>,
    can_occlude: bool,
    random_ticks: bool,
    speed_factor: f32,
    jump_factor: f32,
}

impl Default for Properties {
    /// `Properties.of()`.
    fn default() -> Self {
        Self {
            hardness: 0.0,
            blast_resistance: 0.0,
            requires_correct_tool: false,
            sound_type: "stone".into(),
            map_color: 0,
            instrument: "HARP".into(),
            luminance: None,
            can_occlude: true,
            random_ticks: false,
            speed_factor: 1.0,
            jump_factor: 1.0,
        }
    }
}

impl Properties {
    /// `Properties.ofFullCopy(block)`: what vanilla's block was made with.
    fn of_block(block: &Block) -> Self {
        let state = block.default_state;
        Self {
            hardness: block.hardness,
            blast_resistance: block.blast_resistance,
            requires_correct_tool: state.tool_required(),
            sound_type: pumpkin_data::block_properties::SOUND_TYPES
                .get(usize::from(state.sound_type))
                .map_or_else(|| "stone".into(), |sound| sound.name.to_ascii_lowercase()),
            map_color: block.map_color,
            instrument: format!("{:?}", state.instrument).to_ascii_uppercase(),
            luminance: None,
            can_occlude: state.opacity > 0 || state.is_full_cube(),
            random_ticks: false,
            speed_factor: block.velocity_multiplier,
            jump_factor: block.jump_velocity_multiplier,
        }
    }
}

static PROPERTIES: Mutex<Vec<Properties>> = Mutex::new(Vec::new());

/// A `Block` a mod made, before FML registers it: its properties and class.
pub(super) struct ModBlock {
    properties: Properties,
    class: String,
}

static BLOCKS: Mutex<Vec<ModBlock>> = Mutex::new(Vec::new());

fn properties(object: Option<Object>) -> Option<Properties> {
    match object? {
        Object::BlockProperties(index) => PROPERTIES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(index)
            .cloned(),
        _ => None,
    }
}

fn new_properties(properties: Properties) -> i64 {
    let mut all = PROPERTIES.lock().unwrap_or_else(PoisonError::into_inner);
    all.push(properties);
    add(Object::BlockProperties(all.len() - 1))
}

/// The register's index, which the mod made with `create*`.
fn new_register(modid: String, registry: &'static str) -> i64 {
    let mut all = REGISTERS.lock().unwrap_or_else(PoisonError::into_inner);
    all.push(Register {
        modid,
        registry,
        entries: Vec::new(),
        active: false,
    });
    add(Object::DeferredRegister(all.len() - 1))
}

fn push(register: usize, name: String, factory: Factory) -> Option<i64> {
    let mut all = REGISTERS.lock().unwrap_or_else(PoisonError::into_inner);
    let entries = &mut all.get_mut(register)?.entries;
    entries.push(Entry {
        name,
        factory,
        made: None,
    });
    let entry = entries.len() - 1;
    // The register keeps the mod's lambdas until FML makes the entries.
    retain();
    Some(add(Object::DeferredHolder(register, entry)))
}

/// The slots of `DeferredRegister`, its holders and `BlockBehaviour.Properties`.
pub(super) fn serve(
    (full, class, name, descriptor): (&str, &str, &str, &str),
    this: Option<Object>,
    arguments: &[i64],
) -> Option<Option<i64>> {
    let first = || argument(arguments.first().copied().unwrap_or(0));
    let answer = match (class, name) {
        ("DeferredRegister", "createBlocks") => Some(new_register(read_string(arguments[0])?, "minecraft:block")),
        ("DeferredRegister", "createItems") => Some(new_register(read_string(arguments[0])?, "minecraft:item")),
        // `create(registry or its key, modid)`, and `createDataComponents(key, modid)`.
        ("DeferredRegister", "create" | "createDataComponents") => {
            let registry = match first()? {
                Object::BuiltInRegistry(id) | Object::RegistryKey(id) => id,
                _ => return Some(None),
            };
            Some(new_register(read_string(arguments[1])?, registry))
        }
        ("DeferredRegister" | "DeferredRegister$Blocks" | "DeferredRegister$Items" | "DeferredRegister$DataComponents", "register")
            if descriptor.starts_with("(Lnet/neoforged/bus/api/IEventBus;)")
                || descriptor.starts_with("(Lnet/minecraftforge/eventbus/api/bus/BusGroup;)") =>
        {
            let Object::DeferredRegister(register) = this? else { return Some(None) };
            REGISTERS.lock().unwrap_or_else(PoisonError::into_inner).get_mut(register)?.active = true;
            Some(0)
        }
        ("DeferredRegister$Blocks", "registerBlock") => {
            let Object::DeferredRegister(register) = this? else { return Some(None) };
            let name = read_string(arguments[0])?;
            // `(name, function, properties supplier)`, `(name, function, properties)` or
            // `(name, function)`, whose properties are `Properties.of()`.
            let properties = arguments.get(2).copied();
            push(register, name, Factory::Block { function: arguments[1], properties })
        }
        ("DeferredRegister$Blocks", "registerSimpleBlock") => {
            let Object::DeferredRegister(register) = this? else { return Some(None) };
            let name = read_string(arguments[0])?;
            push(register, name, Factory::Block { function: 0, properties: arguments.get(1).copied() })
        }
        ("DeferredRegister$Items", "registerSimpleBlockItem") => {
            let Object::DeferredRegister(register) = this? else { return Some(None) };
            // `(holder)` names the item as its block; `(name, supplier)` gives a holder.
            let (name, holder) = match descriptor {
                d if d.starts_with("(Ljava/lang/String;") => (Some(read_string(arguments[0])?), arguments[1]),
                _ => (None, arguments[0]),
            };
            let Object::DeferredHolder(block_register, block_entry) = argument(holder)? else {
                return Some(None);
            };
            let name = match name {
                Some(name) => name,
                None => REGISTERS
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .get(block_register)?
                    .entries
                    .get(block_entry)?
                    .name
                    .clone(),
            };
            push(register, name, Factory::BlockItem { block: (block_register, block_entry) })
        }
        ("DeferredRegister" | "DeferredRegister$Blocks" | "DeferredRegister$Items", "register")
            if descriptor.starts_with("(Ljava/lang/String;") =>
        {
            let Object::DeferredRegister(register) = this? else { return Some(None) };
            push(register, read_string(arguments[0])?, Factory::Supplier(arguments[1]))
        }
        // The holders: the registered object, and its key.
        ("DeferredHolder" | "DeferredBlock" | "DeferredItem", "get" | "value") => {
            let Object::DeferredHolder(register, entry) = this? else { return Some(None) };
            let all = REGISTERS.lock().unwrap_or_else(PoisonError::into_inner);
            match all.get(register)?.entries.get(entry)?.made? {
                Made::Block(block) => Some(super::block(block)),
            }
        }
        ("DeferredHolder" | "DeferredBlock" | "DeferredItem", "getId") => {
            let Object::DeferredHolder(register, entry) = this? else { return Some(None) };
            let all = REGISTERS.lock().unwrap_or_else(PoisonError::into_inner);
            let register = all.get(register)?;
            let id = format!("{}:{}", register.modid, register.entries.get(entry)?.name);
            drop(all);
            Some(add(Object::Identifier(id)))
        }
        ("DeferredHolder" | "DeferredBlock" | "DeferredItem" | "Holder" | "Supplier", "instanceof")
            if matches!(this, Some(Object::DeferredHolder(..))) =>
        {
            Some(1)
        }
        // `BlockBehaviour.Properties`.
        ("BlockBehaviour$Properties", "of") => Some(new_properties(Properties::default())),
        ("BlockBehaviour$Properties", "ofFullCopy" | "ofLegacyCopy") => match first()? {
            Object::Block(block) => Some(new_properties(Properties::of_block(block))),
            _ => return Some(None),
        },
        ("BlockBehaviour$Properties", "instanceof") => Some(i64::from(matches!(this, Some(Object::BlockProperties(_))))),
        ("BlockBehaviour$Properties", _) if matches!(this, Some(Object::BlockProperties(_))) => {
            let Some(Object::BlockProperties(index)) = this else { return Some(None) };
            let mut all = PROPERTIES.lock().unwrap_or_else(PoisonError::into_inner);
            let properties = all.get_mut(index)?;
            let float = |at: usize| f32::from_bits(arguments[at] as u32);
            match (name, descriptor) {
                ("strength", "(F)Lnet/minecraft/world/level/block/state/BlockBehaviour$Properties;") => {
                    properties.hardness = float(0);
                    properties.blast_resistance = float(0);
                }
                ("strength", _) => {
                    properties.hardness = float(0);
                    properties.blast_resistance = float(1);
                }
                ("destroyTime", _) => properties.hardness = float(0),
                ("explosionResistance", _) => properties.blast_resistance = float(0),
                ("instabreak", _) => {
                    properties.hardness = 0.0;
                    properties.blast_resistance = 0.0;
                }
                ("requiresCorrectToolForDrops", _) => properties.requires_correct_tool = true,
                ("noOcclusion", _) => properties.can_occlude = false,
                ("randomTicks", _) => properties.random_ticks = true,
                ("mapColor", _) => match argument(arguments[0]) {
                    Some(Object::MapColor(id)) => properties.map_color = id,
                    _ => return Some(None),
                },
                ("sound", _) => match argument(arguments[0]) {
                    Some(Object::SoundType(sound)) => properties.sound_type = sound.to_owned(),
                    _ => return Some(None),
                },
                // The light of each state: the mod's function, which FML evaluates per state.
                ("lightLevel", _) => properties.luminance = Some(arguments[0]),
                ("speedFactor", _) => properties.speed_factor = float(0),
                ("jumpFactor", _) => properties.jump_factor = float(0),
                // The key FML gives the block, and what only the client draws.
                ("setId" | "overrideLootTable" | "overrideDescription" | "noLootTable" | "pushReaction"
                | "isValidSpawn" | "isRedstoneConductor" | "isSuffocating" | "isViewBlocking"
                | "emissiveRendering" | "dynamicShape" | "forceSolidOn" | "forceSolidOff" | "noTerrainParticles"
                | "ignitedByLava" | "replaceable" | "noCollision" | "liquid" | "air", _) => {}
                _ => return Some(None),
            }
            drop(all);
            Some(add(Object::BlockProperties(index)))
        }
        // A block is a `BlockBehaviour`, as vanilla's `Block` extends it.
        ("BlockBehaviour", "instanceof") => Some(i64::from(matches!(this, Some(Object::Block(_) | Object::ModBlock(_))))),
        // `MapColor.WOOD` and the like, and `SoundType.WOOD`.
        ("MapColor", field) if field.starts_with("static.") => {
            let id = u8::try_from(MAP_COLORS.iter().position(|color| *color == &field[7..])?).ok()?;
            Some(constant(Object::MapColor(id), |known| matches!(known, Object::MapColor(other) if *other == id)))
        }
        ("SoundType", field) if field.starts_with("static.") => {
            let name = pumpkin_data::block_properties::SOUND_TYPES
                .iter()
                .find(|sound| sound.name.eq_ignore_ascii_case(&field[7..]))?
                .name;
            Some(constant(Object::SoundType(name), |known| matches!(known, Object::SoundType(other) if *other == name)))
        }
        // `Blocks.WOOL` and the other colour collections, and their colour: the block of that
        // colour, as `white_wool`.
        ("Blocks", field) if field.starts_with("static.") && Block::from_name(&format!("minecraft:white_{}", field[7..].to_ascii_lowercase())).is_some() => {
            Some(add(Object::ColorCollection(field[7..].to_ascii_lowercase())))
        }
        ("ColorCollection", colour) if matches!(this, Some(Object::ColorCollection(_))) => {
            let Some(Object::ColorCollection(kind)) = this else { return Some(None) };
            let colour: String = colour.chars().map(|c| if c.is_ascii_uppercase() { format!("_{}", c.to_ascii_lowercase()) } else { c.to_string() }).collect();
            Some(super::block(Block::from_name(&format!("minecraft:{colour}_{kind}"))?))
        }
        // `new Block(properties)`, or a class of the mod whose constructor is `super(...)`.
        (_, "<init>") if descriptor.starts_with("(Lnet/minecraft/world/level/block/state/BlockBehaviour$Properties;)") =>
        {
            let properties = properties(first())?;
            let mut blocks = BLOCKS.lock().unwrap_or_else(PoisonError::into_inner);
            blocks.push(ModBlock { properties, class: full.to_owned() });
            Some(add(Object::ModBlock(blocks.len() - 1)))
        }
        _ => return None,
    };
    Some(answer)
}

/// FML's `RegisterEvent`: the entries of the registers the mods handed their bus, blocks first
/// and then items, made in the permanent arena and registered as the JAR's content.
pub(super) fn register_all(module: &GeneralModule, jar: &PathBuf) -> Result<(), String> {
    let pending: Vec<(usize, usize, &'static str, String, String)> = REGISTERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .enumerate()
        .filter(|(_, register)| register.active)
        .flat_map(|(index, register)| {
            register.entries.iter().enumerate().map(move |(entry, made)| {
                (index, entry, register.registry, register.modid.clone(), made.name.clone())
            })
        })
        .collect();
    let mut content = FabricContent::default();
    for registry in ["minecraft:block", "minecraft:item"] {
        for (register, entry, _, modid, name) in pending.iter().filter(|pending| pending.2 == registry) {
            let factory = {
                let all = REGISTERS.lock().unwrap_or_else(PoisonError::into_inner);
                match &all[*register].entries[*entry].factory {
                    Factory::Block { function, properties } => Factory::Block { function: *function, properties: *properties },
                    Factory::BlockItem { block } => Factory::BlockItem { block: *block },
                    Factory::Supplier(supplier) => Factory::Supplier(*supplier),
                }
            };
            let key = format!("{modid}:{name}");
            match factory {
                Factory::Block { function, properties } => {
                    let block = make_block(module, function, properties).ok_or_else(|| format!("{key}: el bloque no se pudo crear"))?;
                    content.blocks.push(block.into_content(&key, module));
                }
                Factory::BlockItem { block } => {
                    let block_key = {
                        let all = REGISTERS.lock().unwrap_or_else(PoisonError::into_inner);
                        let register = &all[block.0];
                        format!("{}:{}", register.modid, register.entries[block.1].name)
                    };
                    // NeoForge's `registerSimpleBlockItem` names the item after its block.
                    content.items.push(ContentItem {
                        key,
                        block: Some(block_key),
                        max_stack_size: 64,
                        block_name: true,
                    });
                }
                Factory::Supplier(_) => warn(&format!("{key}: registro {registry} sin modelo")),
            }
        }
    }
    if content.blocks.is_empty() && content.items.is_empty() {
        return Ok(());
    }
    crate::fabric_content::register(&[(jar.clone(), content)]).map_err(|error| error.to_string())?;
    // The holders give the blocks Pumpkin registered.
    let mut all = REGISTERS.lock().unwrap_or_else(PoisonError::into_inner);
    for register in all.iter_mut().filter(|register| register.registry == "minecraft:block") {
        for entry in &mut register.entries {
            entry.made = Block::from_name(&format!("{}:{}", register.modid, entry.name)).map(Made::Block);
        }
    }
    Ok(())
}

/// The block an entry's function makes of its properties, in the permanent arena.
fn make_block(module: &GeneralModule, function: i64, properties: Option<i64>) -> Option<ModBlock> {
    let made = module
        .in_permanent_arena(|| {
            super::together(|| {
                // The properties: a supplier's, the given object, or `Properties.of()`.
                let properties = match properties {
                    Some(word) if matches!(argument(word), Some(Object::BlockProperties(_))) => word,
                    Some(word) => match module.run_lambda(word, &[])? {
                        Ok((0, made)) => made,
                        other => {
                            warn(&format!("DeferredRegister: las propiedades fallaron: {:?}", other.map(|(status, _)| status)));
                            return None;
                        }
                    },
                    None => new_properties(Properties::default()),
                };
                let block = if function == 0 {
                    let properties = self::properties(argument(properties))?;
                    let mut blocks = BLOCKS.lock().unwrap_or_else(PoisonError::into_inner);
                    blocks.push(ModBlock { properties, class: "net/minecraft/world/level/block/Block".into() });
                    add(Object::ModBlock(blocks.len() - 1))
                } else {
                    match module.run_lambda(function, &[properties])? {
                        Ok((0, made)) => made,
                        other => {
                            warn(&format!("DeferredRegister: el bloque falló: {:?}", other.map(|(status, _)| status)));
                            return None;
                        }
                    }
                };
                match argument(block)? {
                    Object::ModBlock(index) => {
                        let blocks = BLOCKS.lock().unwrap_or_else(PoisonError::into_inner);
                        let block = blocks.get(index)?;
                        Some(ModBlock { properties: block.properties.clone(), class: block.class.clone() })
                    }
                    _ => None,
                }
            })
        })
        .ok()
        .flatten()?;
    // The light of the default state, which the mod's function gives.
    let mut made = made;
    if let Some(function) = made.properties.luminance {
        let light = module
            .in_permanent_arena(|| super::together(|| module.run_lambda(function, &[0])))
            .ok()
            .flatten()
            .and_then(Result::ok)
            .filter(|(status, _)| *status == 0)
            .map_or(0, |(_, light)| light);
        made.properties.luminance = Some(light.clamp(0, 15));
    }
    Some(made)
}

impl ModBlock {
    fn into_content(self, key: &str, _module: &GeneralModule) -> ContentBlock {
        let properties = self.properties;
        ContentBlock {
            key: key.to_owned(),
            hardness: properties.hardness,
            blast_resistance: properties.blast_resistance,
            requires_correct_tool: properties.requires_correct_tool,
            sound_type: properties.sound_type,
            map_color: properties.map_color,
            instrument: properties.instrument,
            random_ticks: properties.random_ticks,
            can_occlude: properties.can_occlude,
            experience: None,
            // shortcut: a mod's own block class runs as vanilla's `Block`; compile its methods
            // as Fabric's blocks do when a NeoForge mod needs one.
            class: None,
            speed_factor: properties.speed_factor,
            jump_factor: properties.jump_factor,
            luminance: u8::try_from(properties.luminance.unwrap_or(0)).unwrap_or(0),
        }
    }
}

//! Collective's `DuskConfig` classes, which the host loads and saves natively: a mod's config
//! class has `@DuskConfig.Entry` static fields, sets their defaults in its `<clinit>` and
//! fills `configMetaData` with each field's description before calling `DuskConfig.init`.
//! The reader evaluates exactly those operations and refuses any other, so a class it does not
//! understand fails instead of giving other settings. It reads Collective's own
//! `CollectiveConfigHandler` from the pinned JAR the same way, so none of its text is copied.

use std::{collections::BTreeMap, io::Read, path::Path};

use cafebabe::{
    ClassFile, FieldAccessFlags,
    attributes::{AnnotationElementValue, AttributeData},
    bytecode::Opcode,
    constant_pool::{LiteralConstant, Loadable},
    descriptors::FieldType,
};

use crate::Result;

/// Collective's `DuskConfig`, whose `init` the mods call with their config class.
pub const DUSK_CONFIG: &str = "com/natamus/collective_common_fabric/config/DuskConfig";
/// `DuskConfig.init(name, modid, Class)`, which the compiler rewrites to pass the class name.
pub const INIT: &str = "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/Class;)V";
pub const INIT_BY_NAME: &str = "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V";
const META: &str = "configMetaData";

/// An entry's value, in the field's type.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Boolean(bool),
    Int(i32),
    Text(String),
}

impl Value {
    /// The field descriptor of a value of this type.
    #[must_use]
    pub const fn descriptor(&self) -> &'static str {
        match self {
            Self::Boolean(_) => "Z",
            Self::Int(_) => "I",
            Self::Text(_) => "Ljava/lang/String;",
        }
    }
}

/// A `@DuskConfig.Entry` field: its name, default, annotation values and description.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub default: Value,
    /// `Double.MIN_NORMAL` and `Double.MAX_VALUE` when the annotation leaves them out.
    pub min: f64,
    pub max: f64,
    pub options: Vec<String>,
    pub registry: String,
    /// What of the registry the config screen offers, as `"mobs"`; nothing the server reads.
    pub filter: String,
    pub description: Vec<String>,
}

/// The entries of the config class `class` (`a/b/C`) in the JAR at `jar`, in field order.
pub fn read_from_jar(jar: &Path, class: &str) -> Result<Vec<Entry>> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(jar)?)?;
    let mut bytes = Vec::new();
    archive
        .by_name(&format!("{class}.class"))?
        .read_to_end(&mut bytes)?;
    read(&bytes)
}

/// The members of Collective the host serves: what First Join Message calls.
const SERVED: [(&str, &str); 29] = [
    // Only ModMenu's client entrypoint reaches the config screen; a server never loads it.
    ("config/DuskConfig$DuskConfigScreen", "getScreen"),
    ("check/ShouldLoadCheck", "shouldLoad"),
    ("check/RegisterMod", "register"),
    ("config/DuskConfig", "init"),
    ("config/DuskConfig", "<init>"),
    ("functions/PlayerFunctions", "isJoiningWorldForTheFirstTime"),
    ("functions/ColourFunctions", "getById"),
    ("functions/MessageFunctions", "sendMessage"),
    ("functions/MessageFunctions", "broadcastMessage"),
    // What Villager Names calls.
    ("functions/MessageFunctions", "sendTranslatableMessage"),
    ("config/GenerateJSONFiles", "requestJSONFile"),
    ("config/DuskConfigCustomFile", "addText"),
    ("data/GlobalVariables", "static.femaleNames"),
    ("data/GlobalVariables", "static.maleNames"),
    ("functions/ConfigFunctions", "isInIdList"),
    ("functions/DataFunctions", "getConfigDirectory"),
    ("functions/EntityFunctions", "isModdedVillager"),
    ("functions/EntityFunctions", "nameEntity"),
    ("functions/StringFunctions", "capitalizeEveryWord"),
    ("functions/StringFunctions", "sequenceCount"),
    // What Starter Kit calls on the server.
    ("functions/GearFunctions", "setPlayerGearFromGearString"),
    ("functions/ItemFunctions", "giveOrDropItemStack"),
    ("functions/NumberFunctions", "isNumeric"),
    ("functions/TaskFunctions", "enqueueCollectiveServerTask"),
    ("functions/WorldFunctions", "getWorldPath"),
    ("functions/WorldFunctions", "getWorldFolderName"),
    ("implementations/networking/api/Network", "registerPacket"),
    ("implementations/networking/PacketRegistrar", "registerPacket"),
    ("implementations/networking/api/Dispatcher", "sendToClient"),
];

/// Collective's common code, which its JAR carries once per loader, as Serilum's mods do.
const COMMON: [&str; 3] = [
    "com/natamus/collective_common_fabric/",
    "com/natamus/collective_common_neoforge/",
    "com/natamus/collective_common_forge/",
];

/// `class` (`a/b/C`) after the package of Collective's common code for its loader.
fn common(class: &str) -> Option<&str> {
    COMMON.iter().find_map(|prefix| class.strip_prefix(prefix))
}

/// Whether `class` is `DuskConfig`, in any loader's copy of Collective's common code.
#[must_use]
pub fn is_dusk_config(class: &str) -> bool {
    common(class) == Some("config/DuskConfig")
}

/// Whether `descriptor` is the annotation `DuskConfig.Entry`, in any loader's copy.
#[must_use]
pub fn is_entry(descriptor: &str) -> bool {
    descriptor
        .strip_prefix('L')
        .and_then(|class| class.strip_suffix(';'))
        .and_then(common)
        == Some("config/DuskConfig$Entry")
}

/// Whether the host serves `member` of Collective's class `class` (`a/b/C`). A mod reaches only
/// its loader's copy; the code of Collective for one loader alone is never served.
#[must_use]
pub fn served(class: &str, member: &str) -> bool {
    match common(class) {
        Some(rest) => SERVED.contains(&(rest, member)),
        None => !["fabric", "neoforge", "forge"]
            .iter()
            .any(|loader| class.starts_with(&format!("com/natamus/collective/{loader}/"))),
    }
}

/// The text files of the JAR at `jar` under `prefix`, by their path after it.
pub fn read_resources(jar: &Path, prefix: &str) -> Result<Vec<(String, String)>> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(jar)?)?;
    let mut files = Vec::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let Some(path) = entry.name().strip_prefix(prefix).map(ToOwned::to_owned) else {
            continue;
        };
        if entry.is_file() {
            files.push((path, std::io::read_to_string(&mut entry)?));
        }
    }
    Ok(files)
}

/// The `.json` files of the JAR at `jar` in a `data/<namespace>/<folder>/` folder, by their
/// path after `data/`.
pub fn read_data_json(jar: &Path, folder: &str) -> Result<Vec<(String, String)>> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(jar)?)?;
    let mut files = Vec::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let Some(path) = entry.name().strip_prefix("data/").map(ToOwned::to_owned) else {
            continue;
        };
        if entry.is_file()
            && path.ends_with(".json")
            && path.split('/').nth(1) == Some(folder)
        {
            files.push((path, std::io::read_to_string(&mut entry)?));
        }
    }
    Ok(files)
}

/// A text file of the JAR at `jar`, as Collective reads its language file.
pub fn read_resource(jar: &Path, name: &str) -> Result<String> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(jar)?)?;
    Ok(std::io::read_to_string(archive.by_name(name)?)?)
}

/// A setter the compiler adds to a config class, so the host can give a static field the value
/// it loaded: `dusk$set$<field>`, with the field's type.
#[must_use]
pub fn setter(field: &str) -> String {
    format!("dusk$set${field}")
}

/// The recipe of the first string concatenation in `class.method` of the JAR at `jar`, with
/// `\u{1}` where each argument goes, as `StringConcatFactory.makeConcatWithConstants` takes it:
/// Collective's texts that name the mod are read from its JAR, not copied.
pub fn concat_recipe(jar: &Path, class: &str, method: &str) -> Result<String> {
    use cafebabe::constant_pool::BootstrapArgument;
    let mut archive = zip::ZipArchive::new(std::fs::File::open(jar)?)?;
    let mut bytes = Vec::new();
    archive
        .by_name(&format!("{class}.class"))?
        .read_to_end(&mut bytes)?;
    let parsed = cafebabe::parse_class(&bytes)?;
    let ops = code(&parsed, method).ok_or_else(|| format!("{class}.{method} sin código"))?;
    let index = ops
        .iter()
        .find_map(|op| match op {
            Opcode::Invokedynamic(call) if call.name_and_type.name == "makeConcatWithConstants" => {
                Some(call.attr_index)
            }
            _ => None,
        })
        .ok_or_else(|| format!("{class}.{method} sin concatenación"))?;
    let entry = parsed
        .attributes
        .iter()
        .find_map(|attribute| match &attribute.data {
            AttributeData::BootstrapMethods(entries) => entries.get(usize::from(index)),
            _ => None,
        })
        .ok_or_else(|| format!("{class}: sin el método de arranque {index}"))?;
    match entry.arguments.first() {
        Some(BootstrapArgument::LiteralConstant(LiteralConstant::String(recipe))) => {
            Ok(recipe.to_string())
        }
        _ => Err(format!("{class}.{method}: receta sin modelo").into()),
    }
}

/// The entries of a config class, in field order.
pub fn read(bytes: &[u8]) -> Result<Vec<Entry>> {
    let class = cafebabe::parse_class(bytes)?;
    let name = class.this_class.to_string();
    let defaults = defaults(&class, &name)?;
    let descriptions = descriptions(&class, &name)?;
    let mut entries = Vec::new();
    for field in &class.fields {
        let Some(annotation) =
            field
                .attributes
                .iter()
                .find_map(|attribute| match &attribute.data {
                    AttributeData::RuntimeVisibleAnnotations(list) => list
                        .iter()
                        .find(|annotation| is_entry(&annotation.type_descriptor.to_string())),
                    _ => None,
                })
        else {
            continue;
        };
        if !field.access_flags.contains(FieldAccessFlags::STATIC) {
            return Err(format!("{name}.{}: entrada no estática", field.name).into());
        }
        let mut entry = Entry {
            name: field.name.to_string(),
            default: defaults
                .get(&*field.name)
                .cloned()
                .ok_or_else(|| format!("{name}.{}: sin valor en <clinit>", field.name))?,
            min: f64::from_bits(0x0010_0000_0000_0000),
            max: f64::MAX,
            options: Vec::new(),
            registry: String::new(),
            filter: String::new(),
            description: descriptions.get(&*field.name).cloned().unwrap_or_default(),
        };
        let kind = match (&field.descriptor.field_type, field.descriptor.dimensions) {
            (FieldType::Boolean, 0) => "Z",
            (FieldType::Integer, 0) => "I",
            (FieldType::Object(object), 0) if **object == *"java/lang/String" => {
                "Ljava/lang/String;"
            }
            _ => return Err(format!("{name}.{}: tipo de entrada sin modelo", field.name).into()),
        };
        if entry.default.descriptor() != kind {
            return Err(format!("{name}.{}: valor de otro tipo", field.name).into());
        }
        for element in &annotation.elements {
            match (&*element.name, &element.value) {
                ("min", AnnotationElementValue::DoubleConstant(value)) => entry.min = *value,
                ("max", AnnotationElementValue::DoubleConstant(value)) => entry.max = *value,
                ("registry", AnnotationElementValue::StringConstant(value)) => {
                    entry.registry = value.to_string();
                }
                ("filter", AnnotationElementValue::StringConstant(value)) => {
                    entry.filter = value.to_string();
                }
                ("options", AnnotationElementValue::ArrayValue(values)) => {
                    for value in values {
                        let AnnotationElementValue::StringConstant(option) = value else {
                            return Err(format!("{name}.{}: opción sin modelo", field.name).into());
                        };
                        entry.options.push(option.to_string());
                    }
                }
                (other, _) => {
                    return Err(format!("{name}.{}: Entry.{other} sin modelo", field.name).into());
                }
            }
        }
        entries.push(entry);
    }
    Ok(entries)
}

pub(super) fn code<'c>(class: &'c ClassFile<'_>, method: &str) -> Option<Vec<&'c Opcode<'c>>> {
    let method = class
        .methods
        .iter()
        .find(|candidate| candidate.name == method)?;
    method
        .attributes
        .iter()
        .find_map(|attribute| match &attribute.data {
            AttributeData::Code(code) => code
                .bytecode
                .as_ref()
                .map(|bytecode| bytecode.opcodes.iter().map(|(_, op)| op).collect()),
            _ => None,
        })
}

fn constant(op: &Opcode<'_>) -> Option<Value> {
    Some(match op {
        Opcode::Iconst0 => Value::Int(0),
        Opcode::Iconst1 => Value::Int(1),
        Opcode::Iconst2 => Value::Int(2),
        Opcode::Iconst3 => Value::Int(3),
        Opcode::Iconst4 => Value::Int(4),
        Opcode::Iconst5 => Value::Int(5),
        Opcode::IconstM1 => Value::Int(-1),
        Opcode::Bipush(value) => Value::Int(i32::from(*value)),
        Opcode::Sipush(value) => Value::Int(i32::from(*value)),
        Opcode::Ldc(Loadable::LiteralConstant(literal))
        | Opcode::LdcW(Loadable::LiteralConstant(literal))
        | Opcode::Ldc2W(Loadable::LiteralConstant(literal)) => match literal {
            LiteralConstant::Integer(value) => Value::Int(*value),
            LiteralConstant::String(value) => Value::Text(value.to_string()),
            _ => return None,
        },
        _ => return None,
    })
}

/// The values `<clinit>` stores in the class's fields, `configMetaData`'s map aside.
pub(super) fn defaults(class: &ClassFile<'_>, name: &str) -> Result<BTreeMap<String, Value>> {
    let ops = code(class, "<clinit>").ok_or_else(|| format!("{name} sin <clinit>"))?;
    let mut values = BTreeMap::new();
    let mut pending: Option<Value> = None;
    let mut map = false;
    for op in ops {
        match op {
            Opcode::New(class) if **class == *"java/util/HashMap" => map = true,
            Opcode::Dup if map => {}
            Opcode::Invokespecial(call)
                if map
                    && call.class_name == "java/util/HashMap"
                    && call.name_and_type.name == "<init>" => {}
            Opcode::Putstatic(field) if field.class_name == name => {
                let field_name = field.name_and_type.name.to_string();
                if field_name == META && map {
                    map = false;
                    continue;
                }
                let value = pending
                    .take()
                    .ok_or_else(|| format!("{name}.{field_name}: sin constante"))?;
                // A boolean field is an int on the stack.
                let value = match (&*field.name_and_type.descriptor, value) {
                    ("Z", Value::Int(bit)) => Value::Boolean(bit != 0),
                    (_, value) => value,
                };
                values.insert(field_name, value);
            }
            Opcode::Return => break,
            other => {
                pending = Some(
                    constant(other)
                        .ok_or_else(|| format!("{name}.<clinit>: {other:?} fuera del lector"))?,
                );
            }
        }
    }
    Ok(values)
}

/// The descriptions the class puts in `configMetaData` before calling `DuskConfig.init`.
fn descriptions(class: &ClassFile<'_>, name: &str) -> Result<BTreeMap<String, Vec<String>>> {
    let calls_init = |op: &&Opcode<'_>| {
        matches!(op, Opcode::Invokestatic(call) if is_dusk_config(&call.class_name)
            && call.name_and_type.name == "init")
    };
    let Some(ops) = class
        .methods
        .iter()
        .filter_map(|method| code(class, &method.name))
        .find(|ops| ops.iter().any(calls_init))
    else {
        return Err(format!("{name}: ningún método llama a DuskConfig.init").into());
    };
    #[derive(Clone)]
    enum Item {
        Map,
        Int(i32),
        Text(String),
        Array(Vec<Option<String>>),
        List(Vec<String>),
        Class,
        Other,
    }
    let mut stack: Vec<Item> = Vec::new();
    let mut found = BTreeMap::new();
    let refuse = |op: &Opcode<'_>| format!("{name}: {op:?} fuera del lector de configMetaData");
    for op in ops {
        match op {
            Opcode::Getstatic(field)
                if field.class_name == name && field.name_and_type.name == META =>
            {
                stack.push(Item::Map);
            }
            Opcode::Ldc(Loadable::ClassInfo(_)) | Opcode::LdcW(Loadable::ClassInfo(_)) => {
                stack.push(Item::Class);
            }
            Opcode::Dup => stack.push(stack.last().cloned().ok_or_else(|| refuse(op))?),
            Opcode::Anewarray(_) => {
                let Some(Item::Int(length)) = stack.pop() else {
                    return Err(refuse(op).into());
                };
                stack.push(Item::Array(vec![None; usize::try_from(length)?]));
            }
            Opcode::Aastore => {
                let (Some(Item::Text(value)), Some(Item::Int(index)), Some(Item::Array(mut array))) =
                    (stack.pop(), stack.pop(), stack.pop())
                else {
                    return Err(refuse(op).into());
                };
                *array
                    .get_mut(usize::try_from(index)?)
                    .ok_or_else(|| refuse(op))? = Some(value);
                // `dup` left the array below: replace that copy with the filled one.
                let Some(Item::Array(_)) = stack.pop() else {
                    return Err(refuse(op).into());
                };
                stack.push(Item::Array(array));
            }
            Opcode::Invokestatic(call)
                if call.class_name == "java/util/Arrays" && call.name_and_type.name == "asList" =>
            {
                let Some(Item::Array(array)) = stack.pop() else {
                    return Err(refuse(op).into());
                };
                let list = array
                    .into_iter()
                    .collect::<Option<Vec<_>>>()
                    .ok_or_else(|| refuse(op))?;
                stack.push(Item::List(list));
            }
            Opcode::Invokevirtual(call) | Opcode::Invokeinterface(call, _)
                if matches!(&*call.class_name, "java/util/HashMap" | "java/util/Map")
                    && call.name_and_type.name == "put" =>
            {
                let (Some(Item::List(list)), Some(Item::Text(key)), Some(Item::Map)) =
                    (stack.pop(), stack.pop(), stack.pop())
                else {
                    return Err(refuse(op).into());
                };
                found.insert(key, list);
                stack.push(Item::Other);
            }
            Opcode::Pop => {
                stack.pop().ok_or_else(|| refuse(op))?;
            }
            Opcode::Invokestatic(call)
                if is_dusk_config(&call.class_name) && call.name_and_type.name == "init" =>
            {
                return Ok(found);
            }
            other => match constant(other) {
                Some(Value::Int(value)) => stack.push(Item::Int(value)),
                Some(Value::Text(text)) => stack.push(Item::Text(text)),
                _ => return Err(refuse(other).into()),
            },
        }
    }
    Err(format!("{name}: DuskConfig.init sin alcanzar").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_loaders_copy_of_collective_is_served_alike() {
        for loader in ["fabric", "neoforge", "forge"] {
            let common = format!("com/natamus/collective_common_{loader}/");
            assert!(served(&format!("{common}config/DuskConfig"), "init"));
            // Villager Names' JSON files: the host writes them (`collective.rs`).
            assert!(served(&format!("{common}config/GenerateJSONFiles"), "requestJSONFile"));
            assert!(!served(&format!("{common}config/GenerateJSONFiles"), "unknown"));
            assert!(!served(&format!("com/natamus/collective/{loader}/callbacks/X"), "static.Y"));
            assert!(is_dusk_config(&format!("{common}config/DuskConfig")));
            assert!(is_entry(&format!("L{common}config/DuskConfig$Entry;")));
        }
        assert!(!is_dusk_config("com/natamus/collective_common_quilt/config/DuskConfig"));
    }

    /// First Join Message's config class, when its JAR is at `FJM_JAR`.
    #[test]
    #[ignore = "needs the First Join Message JAR"]
    fn reads_first_join_message_config() {
        let Some(jar) = std::env::var_os("FJM_JAR") else {
            return;
        };
        let entries = read_from_jar(
            Path::new(&jar),
            "com/serilum/firstjoinmessage_common_fabric/config/ConfigHandler",
        )
        .unwrap_or_else(|error| panic!("{error}"));
        let names: Vec<_> = entries.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "firstJoinMessage",
                "firstJoinMessageTextFormattingColourIndex",
                "serverBroadcastMessage",
                "serverBroadcastMessageTextFormattingColourIndex"
            ]
        );
        assert_eq!(entries[1].default, Value::Int(2));
        assert_eq!((entries[1].min, entries[1].max), (0.0, 15.0));
        assert_eq!(entries[2].default, Value::Text(String::new()));
        assert_eq!(entries[0].description.len(), 1);
    }
}

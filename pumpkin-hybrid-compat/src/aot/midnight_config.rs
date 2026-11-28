//! MidnightLib's `MidnightConfig` classes, which the host loads and saves natively: a mod's
//! config class has `@MidnightConfig.Entry` static fields, sets their defaults in its
//! `<clinit>` and calls `MidnightConfig.init(modid, Class)`. The reader takes boolean and string
//! entries without annotation values, the only ones the pinned mods have, and refuses others.

use std::{io::Read, path::Path};

use cafebabe::{
    FieldAccessFlags,
    attributes::AttributeData,
    bytecode::Opcode,
    constant_pool::{LiteralConstant, Loadable},
    descriptors::FieldType,
};

pub use super::dusk_config::Value;
use crate::Result;

const MIDNIGHT_CONFIG: &str = "eu/midnightdust/lib/config/MidnightConfig";
const ENTRY: &str = "Leu/midnightdust/lib/config/MidnightConfig$Entry;";

/// A config class's mod id and entries, in field order.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub modid: String,
    pub entries: Vec<(String, Value)>,
}

/// The config class `class` (`a/b/C`) of the JAR at `jar`.
pub fn read(jar: &Path, class: &str) -> Result<Config> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(jar)?)?;
    let mut bytes = Vec::new();
    archive
        .by_name(&format!("{class}.class"))?
        .read_to_end(&mut bytes)?;
    let parsed = cafebabe::parse_class(&bytes)?;
    let defaults = super::dusk_config::defaults(&parsed, class)?;
    let mut entries = Vec::new();
    for field in &parsed.fields {
        let mut entry = false;
        for attribute in &field.attributes {
            if let AttributeData::RuntimeVisibleAnnotations(list) = &attribute.data {
                for annotation in list {
                    if annotation.type_descriptor.to_string() != ENTRY
                        || !annotation.elements.is_empty()
                    {
                        return Err(format!("{class}.{}: anotación sin modelo", field.name).into());
                    }
                    entry = true;
                }
            }
        }
        if !entry {
            continue;
        }
        if !field.access_flags.contains(FieldAccessFlags::STATIC) {
            return Err(format!("{class}.{}: entrada no estática", field.name).into());
        }
        let value = defaults
            .get(&*field.name)
            .cloned()
            .ok_or_else(|| format!("{class}.{}: sin valor en <clinit>", field.name))?;
        let kind = match (&field.descriptor.field_type, field.descriptor.dimensions) {
            (FieldType::Boolean, 0) => "Z",
            (FieldType::Object(object), 0) if **object == *"java/lang/String" => {
                "Ljava/lang/String;"
            }
            _ => "",
        };
        if value.descriptor() != kind {
            return Err(format!("{class}.{}: tipo de entrada sin modelo", field.name).into());
        }
        entries.push((field.name.to_string(), value));
    }
    let mut modid = None;
    for method in &parsed.methods {
        let Some(ops) = super::dusk_config::code(&parsed, &method.name) else {
            continue;
        };
        for window in ops.windows(3) {
            if let [
                Opcode::Ldc(Loadable::LiteralConstant(LiteralConstant::String(id))),
                Opcode::Ldc(Loadable::ClassInfo(owner)),
                Opcode::Invokestatic(call),
            ] = window
                && call.class_name == MIDNIGHT_CONFIG
                && matches!(&*call.name_and_type.name, "init" | "register")
                && **owner == *class
            {
                modid = Some(id.to_string());
            }
        }
    }
    Ok(Config {
        modid: modid
            .ok_or_else(|| format!("{class}: ningún método llama a MidnightConfig.init"))?,
        entries,
    })
}

/// Gson's pretty JSON of the entries, as `MidnightConfig.writeChanges` writes the file: two
/// spaces, no final newline, HTML characters escaped.
#[must_use]
pub fn write(entries: &[(String, Value)]) -> String {
    let mut out = String::from("{");
    for (index, (name, value)) in entries.iter().enumerate() {
        out.push_str(if index == 0 { "\n  " } else { ",\n  " });
        out.push_str(&gson_string(name));
        out.push_str(": ");
        match value {
            Value::Boolean(bit) => out.push_str(if *bit { "true" } else { "false" }),
            Value::Int(number) => out.push_str(&number.to_string()),
            Value::Text(text) => out.push_str(&gson_string(text)),
        }
    }
    out.push_str(if entries.is_empty() { "}" } else { "\n}" });
    out
}

/// `JsonWriter.string` with Gson's default HTML escaping.
fn gson_string(text: &str) -> String {
    let mut out = String::from("\"");
    for unit in text.chars() {
        match unit {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\u{c}' => out.push_str("\\f"),
            '<' | '>' | '&' | '=' | '\'' | '\u{2028}' | '\u{2029}' => {
                out.push_str(&format!("\\u{:04x}", u32::from(unit)));
            }
            c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_as_gson() {
        let entries = [
            ("importModdedItems".to_owned(), Value::Boolean(true)),
            ("blacklisted".to_owned(), Value::Text("a<b".to_owned())),
        ];
        assert_eq!(
            write(&entries),
            "{\n  \"importModdedItems\": true,\n  \"blacklisted\": \"a\\u003cb\"\n}"
        );
    }

    /// Repurposed Structures' config class, when its JAR is at `RS_JAR`.
    #[test]
    #[ignore = "needs the Repurposed Structures JAR"]
    fn reads_repurposed_structures_config() {
        let Some(jar) = std::env::var_os("RS_JAR") else {
            return;
        };
        let config = read(
            Path::new(&jar),
            "com/telepathicgrunt/repurposedstructures/configs/RSModdedLootConfig",
        )
        .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(config.modid, "repurposed_structures");
        assert_eq!(
            config.entries,
            [
                ("importModdedItems".to_owned(), Value::Boolean(true)),
                (
                    "blacklistedRSLoottablesFromImportingModdedItems".to_owned(),
                    Value::Text(String::new())
                ),
            ]
        );
    }
}

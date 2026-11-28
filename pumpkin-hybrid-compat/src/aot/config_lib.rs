//! SuperMartijn642's Config Lib TOML configs, which the host loads and saves natively: a mod's
//! config class builds them in its `<clinit>` with `ConfigBuilders.newTomlConfig`, `comment` and
//! `define`, then `build`. The reader evaluates exactly those calls and refuses any other, so a
//! class it does not understand fails instead of giving other options. The mods' licenses are
//! «All rights reserved», so their texts are read from the JARs, not copied.

use std::{io::Read, path::Path};

use cafebabe::{
    attributes::AttributeData,
    bytecode::Opcode,
    constant_pool::{LiteralConstant, Loadable},
};

use crate::Result;

const BUILDERS: &str = "com/supermartijn642/configlib/api/ConfigBuilders";
const BUILDER: &str = "com/supermartijn642/configlib/api/IConfigBuilder";

/// An option's type, default and range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Bool(bool),
    Double { default: f64, min: f64, max: f64 },
}

/// An option of the config, in the order the class defines them.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub comment: Option<String>,
    pub kind: Kind,
}

/// A config class's TOML config: its mod id and options.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub modid: String,
    pub entries: Vec<Entry>,
}

/// Config Lib's hints, with `\u{1}` where each value goes: a boolean's and a double's.
#[derive(Clone, Debug, PartialEq)]
pub struct Hints {
    pub boolean: String,
    pub double: String,
}

/// Reads Config Lib's hints from its JAR.
pub fn hints(jar: &Path) -> Result<Hints> {
    const TOML: &str = "com/supermartijn642/configlib/toml";
    Ok(Hints {
        boolean: super::dusk_config::concat_recipe(
            jar,
            &format!("{TOML}/TomlBooleanConfigEntry"),
            "getAllowedValuesHint",
        )?,
        double: super::dusk_config::concat_recipe(
            jar,
            &format!("{TOML}/TomlDoubleConfigEntry"),
            "getAllowedValuesHint",
        )?,
    })
}

#[derive(Clone)]
enum Item {
    Null,
    Int(i32),
    Double(f64),
    Text(String),
    Builder,
    Supplier,
}

/// The config `class` (`a/b/C`) of the JAR at `jar` builds in its `<clinit>`.
pub fn read(jar: &Path, class: &str) -> Result<Config> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(jar)?)?;
    let mut bytes = Vec::new();
    archive
        .by_name(&format!("{class}.class"))?
        .read_to_end(&mut bytes)?;
    let parsed = cafebabe::parse_class(&bytes)?;
    let ops: Vec<&Opcode<'_>> = parsed
        .methods
        .iter()
        .find(|method| method.name == "<clinit>")
        .and_then(|method| {
            method
                .attributes
                .iter()
                .find_map(|attribute| match &attribute.data {
                    AttributeData::Code(code) => code.bytecode.as_ref(),
                    _ => None,
                })
        })
        .map(|bytecode| bytecode.opcodes.iter().map(|(_, op)| op).collect())
        .ok_or_else(|| format!("{class} sin <clinit>"))?;
    let refuse =
        |op: &Opcode<'_>| format!("{class}.<clinit>: {op:?} fuera del lector de Config Lib");
    let mut stack: Vec<Item> = Vec::new();
    let mut local: Option<Item> = None;
    let mut modid = None;
    let mut comment: Option<String> = None;
    let mut entries = Vec::new();
    let mut built = false;
    for op in ops {
        match op {
            Opcode::AconstNull => stack.push(Item::Null),
            Opcode::Iconst0 => stack.push(Item::Int(0)),
            Opcode::Iconst1 => stack.push(Item::Int(1)),
            Opcode::Dconst0 => stack.push(Item::Double(0.0)),
            Opcode::Dconst1 => stack.push(Item::Double(1.0)),
            Opcode::Ldc(Loadable::LiteralConstant(literal))
            | Opcode::LdcW(Loadable::LiteralConstant(literal))
            | Opcode::Ldc2W(Loadable::LiteralConstant(literal)) => stack.push(match literal {
                LiteralConstant::String(text) => Item::Text(text.to_string()),
                LiteralConstant::Integer(value) => Item::Int(*value),
                LiteralConstant::Double(value) => Item::Double(*value),
                _ => return Err(refuse(op).into()),
            }),
            Opcode::Astore(0) => local = stack.pop(),
            Opcode::Aload(0) => stack.push(local.clone().ok_or_else(|| refuse(op))?),
            Opcode::Invokestatic(call)
                if call.class_name == BUILDERS && call.name_and_type.name == "newTomlConfig" =>
            {
                // `newTomlConfig(modid, name, client)`: a common config without a name.
                let (Some(Item::Int(0)), Some(Item::Null), Some(Item::Text(id))) =
                    (stack.pop(), stack.pop(), stack.pop())
                else {
                    return Err(refuse(op).into());
                };
                modid = Some(id);
                stack.push(Item::Builder);
            }
            Opcode::Invokeinterface(call, _) if call.class_name == BUILDER => {
                match (&*call.name_and_type.name, &*call.name_and_type.descriptor) {
                    (
                        "comment",
                        "(Ljava/lang/String;)Lcom/supermartijn642/configlib/api/IConfigBuilder;",
                    ) => {
                        let (Some(Item::Text(text)), Some(Item::Builder)) =
                            (stack.pop(), stack.pop())
                        else {
                            return Err(refuse(op).into());
                        };
                        comment = Some(text);
                        stack.push(Item::Builder);
                    }
                    ("define", "(Ljava/lang/String;Z)Ljava/util/function/Supplier;") => {
                        let (Some(Item::Int(bit)), Some(Item::Text(name)), Some(Item::Builder)) =
                            (stack.pop(), stack.pop(), stack.pop())
                        else {
                            return Err(refuse(op).into());
                        };
                        entries.push(Entry {
                            name,
                            comment: comment.take(),
                            kind: Kind::Bool(bit != 0),
                        });
                        stack.push(Item::Supplier);
                    }
                    ("define", "(Ljava/lang/String;DDD)Ljava/util/function/Supplier;") => {
                        let (
                            Some(Item::Double(max)),
                            Some(Item::Double(min)),
                            Some(Item::Double(default)),
                            Some(Item::Text(name)),
                            Some(Item::Builder),
                        ) = (
                            stack.pop(),
                            stack.pop(),
                            stack.pop(),
                            stack.pop(),
                            stack.pop(),
                        )
                        else {
                            return Err(refuse(op).into());
                        };
                        entries.push(Entry {
                            name,
                            comment: comment.take(),
                            kind: Kind::Double { default, min, max },
                        });
                        stack.push(Item::Supplier);
                    }
                    ("build", "()V") => {
                        let Some(Item::Builder) = stack.pop() else {
                            return Err(refuse(op).into());
                        };
                        built = true;
                    }
                    _ => return Err(refuse(op).into()),
                }
            }
            Opcode::Putstatic(field) if field.class_name == class => {
                let Some(Item::Supplier) = stack.pop() else {
                    return Err(refuse(op).into());
                };
            }
            Opcode::Return => break,
            other => return Err(refuse(other).into()),
        }
    }
    if !built {
        return Err(format!("{class}: la configuración no llega a build").into());
    }
    Ok(Config {
        modid: modid.ok_or_else(|| format!("{class} sin newTomlConfig"))?,
        entries,
    })
}

/// Java's `Double.toString` for the values a config holds: the shortest digits that read back,
/// with a fraction always.
// shortcut: scientific notation, which Java uses below 10⁻³ and from 10⁷, is not written; no
// config of the pinned mods has such a value.
#[must_use]
pub fn java_double(value: f64) -> String {
    let text = format!("{value}");
    if text.contains('.') || text.contains("inf") || text.contains("NaN") {
        text
    } else {
        format!("{text}.0")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doubles_read_as_java_writes_them() {
        assert_eq!(java_double(1.0), "1.0");
        assert_eq!(java_double(0.01), "0.01");
        assert_eq!(java_double(10.0), "10.0");
    }

    /// Ore Growth's config class, when its JAR is at `ORE_GROWTH_JAR`.
    #[test]
    #[ignore = "needs the Ore Growth JAR"]
    fn reads_ore_growth_config() {
        let Some(jar) = std::env::var_os("ORE_GROWTH_JAR") else {
            return;
        };
        let config = read(
            Path::new(&jar),
            "com/supermartijn642/oregrowth/OreGrowthConfig",
        )
        .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(config.modid, "oregrowth");
        let names: Vec<_> = config
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert_eq!(
            names,
            [
                "enableRecipes",
                "spawnChanceScalar",
                "growthChanceScalar",
                "allowPistonToBypassToolRequirement"
            ]
        );
        assert_eq!(
            config.entries[1].kind,
            Kind::Double {
                default: 1.0,
                min: 0.01,
                max: 10.0
            }
        );
    }
}

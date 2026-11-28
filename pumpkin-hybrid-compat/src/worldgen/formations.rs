//! The tables of Formations' `BiomeReplacementProcessor`, read from the pinned JAR the
//! instance installs: its `<clinit>` builds them from `Pair.of(Blocks.X, List.of(Biomes.Y,
//! ...))` entries passed to `addReplacements` and `addSoilReplacements`. The reader evaluates
//! exactly those operations and refuses any other, so a different build of the class fails
//! instead of giving other tables.

use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    path::Path,
};

use cafebabe::{attributes::AttributeData, bytecode::Opcode};

use crate::Result;

const CLASS: &str =
    "com/supermartijn642/formations/structure/processors/BiomeReplacementProcessor.class";

/// Biome to (block to block) maps, by `minecraft:` id; `replaceable` is `REPLACEABLE_BLOCKS`.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct BiomeTables {
    pub replacements: BTreeMap<String, BTreeMap<String, String>>,
    pub soil: BTreeMap<String, BTreeMap<String, String>>,
    pub replaceable: BTreeSet<String>,
}

/// Reads the tables from the Formations JAR at `jar`.
pub fn read_biome_tables(jar: &Path) -> Result<BiomeTables> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(jar)?)?;
    let mut bytes = Vec::new();
    archive.by_name(CLASS)?.read_to_end(&mut bytes)?;
    let class = cafebabe::parse_class(&bytes)?;
    let code = class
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
        .ok_or("BiomeReplacementProcessor sin <clinit>")?;
    let ops: Vec<_> = code.opcodes.iter().map(|(_, op)| op).collect();
    evaluate(&ops)
}

#[derive(Clone, Debug)]
enum Value {
    Null,
    Int(i32),
    Block(String),
    Biome(String),
    /// An index into the arrays, which `dup` shares.
    Array(usize),
    List(Vec<Value>),
    Pair(Box<Value>, Box<Value>),
    /// What the class's own fields and codec hold: never part of a table.
    Other,
}

fn id(field: &str) -> String {
    format!("minecraft:{}", field.to_ascii_lowercase())
}

fn evaluate(ops: &[&Opcode<'_>]) -> Result<BiomeTables> {
    let mut tables = BiomeTables::default();
    let mut stack: Vec<Value> = Vec::new();
    let mut arrays: Vec<Vec<Value>> = Vec::new();
    let pop = |stack: &mut Vec<Value>| stack.pop().ok_or("pila vacía en BiomeReplacementProcessor");
    for op in ops {
        match op {
            Opcode::AconstNull => stack.push(Value::Null),
            Opcode::IconstM1 => stack.push(Value::Int(-1)),
            Opcode::Iconst0 => stack.push(Value::Int(0)),
            Opcode::Iconst1 => stack.push(Value::Int(1)),
            Opcode::Iconst2 => stack.push(Value::Int(2)),
            Opcode::Iconst3 => stack.push(Value::Int(3)),
            Opcode::Iconst4 => stack.push(Value::Int(4)),
            Opcode::Iconst5 => stack.push(Value::Int(5)),
            Opcode::Bipush(value) => stack.push(Value::Int(i32::from(*value))),
            Opcode::Sipush(value) => stack.push(Value::Int(i32::from(*value))),
            Opcode::Dup => {
                let top = stack.last().cloned().ok_or("dup sin valor")?;
                stack.push(top);
            }
            Opcode::Anewarray(_) => {
                let Value::Int(length) = pop(&mut stack)? else {
                    return Err("anewarray sin longitud".into());
                };
                arrays.push(vec![Value::Null; usize::try_from(length)?]);
                stack.push(Value::Array(arrays.len() - 1));
            }
            Opcode::Aastore => {
                let value = pop(&mut stack)?;
                let (Value::Int(index), Value::Array(array)) = (pop(&mut stack)?, pop(&mut stack)?)
                else {
                    return Err("aastore fuera de un array".into());
                };
                *arrays[array]
                    .get_mut(usize::try_from(index)?)
                    .ok_or("aastore fuera de rango")? = value;
            }
            Opcode::Getstatic(field) => stack.push(match &*field.class_name {
                "net/minecraft/world/level/block/Blocks" => {
                    Value::Block(id(&field.name_and_type.name))
                }
                "net/minecraft/world/level/biome/Biomes" => {
                    Value::Biome(id(&field.name_and_type.name))
                }
                _ => return Err(format!("getstatic {} fuera del lector", field.class_name).into()),
            }),
            Opcode::Invokestatic(call) => {
                let descriptor = &*call.name_and_type.descriptor;
                match (&*call.class_name, &*call.name_and_type.name) {
                    ("java/util/List", "of") => {
                        let count = descriptor.matches("Ljava/lang/Object;").count();
                        let mut items: Vec<Value> = (0..count)
                            .map(|_| pop(&mut stack))
                            .collect::<std::result::Result<_, _>>()?;
                        items.reverse();
                        if descriptor.starts_with("([Ljava/lang/Object;)") {
                            let Some(Value::Array(array)) = items.pop() else {
                                return Err("List.of sin array".into());
                            };
                            items.clone_from(&arrays[array]);
                        }
                        stack.push(Value::List(items));
                    }
                    ("com/mojang/datafixers/util/Pair", "of") => {
                        let second = pop(&mut stack)?;
                        let first = pop(&mut stack)?;
                        stack.push(Value::Pair(Box::new(first), Box::new(second)));
                    }
                    (_, name @ ("addReplacements" | "addSoilReplacements")) => {
                        let Value::Array(array) = pop(&mut stack)? else {
                            return Err(format!("{name} sin array").into());
                        };
                        let map = if name == "addReplacements" {
                            &mut tables.replacements
                        } else {
                            &mut tables.soil
                        };
                        add(map, &mut tables.replaceable, &arrays[array])?;
                    }
                    ("com/mojang/serialization/MapCodec", "unit") => {
                        pop(&mut stack)?;
                        stack.push(Value::Other);
                    }
                    (class, name) => {
                        return Err(format!("llamada {class}.{name} fuera del lector").into());
                    }
                }
            }
            // The codec's supplier and the class's own empty maps and set.
            Opcode::Invokedynamic(_) => stack.push(Value::Other),
            Opcode::New(_) => stack.push(Value::Other),
            Opcode::Invokespecial(call) if call.name_and_type.name == "<init>" => {
                pop(&mut stack)?;
            }
            Opcode::Putstatic(_) => {
                pop(&mut stack)?;
            }
            Opcode::Return => {}
            other => return Err(format!("{other:?} fuera del lector de Formations").into()),
        }
    }
    Ok(tables)
}

/// `addReplacements` and `addSoilReplacements`: every other block of the group becomes the
/// entry's block in the entry's biomes, in Formations' order, later puts winning.
fn add(
    map: &mut BTreeMap<String, BTreeMap<String, String>>,
    replaceable: &mut BTreeSet<String>,
    entries: &[Value],
) -> Result<()> {
    let entries: Vec<(Option<&str>, Vec<&str>)> = entries
        .iter()
        .map(|entry| {
            let Value::Pair(block, biomes) = entry else {
                return Err("entrada sin Pair".into());
            };
            let block = match &**block {
                Value::Block(block) => Some(block.as_str()),
                Value::Null => None,
                _ => return Err("Pair sin bloque".into()),
            };
            let Value::List(biomes) = &**biomes else {
                return Err("Pair sin lista de biomas".into());
            };
            let biomes = biomes
                .iter()
                .map(|biome| match biome {
                    Value::Biome(biome) => Ok(biome.as_str()),
                    _ => Err("lista con algo que no es un bioma".into()),
                })
                .collect::<Result<_>>()?;
            Ok((block, biomes))
        })
        .collect::<Result<_>>()?;
    for (i, (block, biomes)) in entries.iter().enumerate() {
        for biome in biomes {
            let replacements = map.entry((*biome).to_owned()).or_default();
            // `REPLACEABLE_BLOCKS.add(null)` changes nothing a real block can match.
            if let Some(block) = block {
                replaceable.insert((*block).to_owned());
            }
            for (j, (other, _)) in entries.iter().enumerate() {
                if i != j
                    && other != block
                    && let (Some(other), Some(block)) = (other, block)
                {
                    replacements.insert((*other).to_owned(), (*block).to_owned());
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cafebabe::constant_pool::{MemberRef, NameAndType};
    use std::borrow::Cow;

    fn get(class: &str, name: &str) -> Opcode<'static> {
        Opcode::Getstatic(MemberRef {
            class_name: Cow::Owned(class.to_owned()),
            name_and_type: NameAndType {
                name: Cow::Owned(name.to_owned()),
                descriptor: Cow::Borrowed("Ljava/lang/Object;"),
            },
        })
    }

    fn call(class: &str, name: &str, descriptor: &str) -> Opcode<'static> {
        Opcode::Invokestatic(MemberRef {
            class_name: Cow::Owned(class.to_owned()),
            name_and_type: NameAndType {
                name: Cow::Owned(name.to_owned()),
                descriptor: Cow::Owned(descriptor.to_owned()),
            },
        })
    }

    #[test]
    fn evaluates_a_replacement_group_as_formations_does() {
        const BLOCKS: &str = "net/minecraft/world/level/block/Blocks";
        const BIOMES: &str = "net/minecraft/world/level/biome/Biomes";
        let list1 = call(
            "java/util/List",
            "of",
            "(Ljava/lang/Object;)Ljava/util/List;",
        );
        let pair = call(
            "com/mojang/datafixers/util/Pair",
            "of",
            "(Ljava/lang/Object;Ljava/lang/Object;)Lcom/mojang/datafixers/util/Pair;",
        );
        let ops = [
            Opcode::Iconst3,
            Opcode::Anewarray(cafebabe::constant_pool::ObjectArrayType::BinaryName(
                Cow::Borrowed("com/mojang/datafixers/util/Pair"),
            )),
            Opcode::Dup,
            Opcode::Iconst0,
            get(BLOCKS, "OAK_PLANKS"),
            get(BIOMES, "PLAINS"),
            list1.clone(),
            pair.clone(),
            Opcode::Aastore,
            Opcode::Dup,
            Opcode::Iconst1,
            get(BLOCKS, "SPRUCE_PLANKS"),
            get(BIOMES, "TAIGA"),
            list1.clone(),
            pair.clone(),
            Opcode::Aastore,
            Opcode::Dup,
            Opcode::Iconst2,
            Opcode::AconstNull,
            get(BIOMES, "DESERT"),
            list1,
            pair,
            Opcode::Aastore,
            call(
                "x",
                "addReplacements",
                "([Lcom/mojang/datafixers/util/Pair;)V",
            ),
            Opcode::Return,
        ];
        let tables = evaluate(&ops.iter().collect::<Vec<_>>()).unwrap();
        let plains = &tables.replacements["minecraft:plains"];
        assert_eq!(plains["minecraft:spruce_planks"], "minecraft:oak_planks");
        // A null entry's biome gets a map, but nothing is replaced into nothing.
        assert!(tables.replacements["minecraft:desert"].is_empty());
        assert_eq!(tables.replaceable.len(), 2);
        let refused = [get("net/minecraft/world/item/Items", "STICK")];
        assert!(evaluate(&refused.iter().collect::<Vec<_>>()).is_err());
    }

    /// The tables of the real JAR equal a dump from the JVM (`Dump.java` running the class on
    /// the server's classes): FORMATIONS_JAR and FORMATIONS_DUMP point at them.
    #[test]
    #[ignore = "set FORMATIONS_JAR and FORMATIONS_DUMP"]
    fn reads_the_same_tables_as_the_jvm() {
        let tables =
            read_biome_tables(Path::new(&std::env::var("FORMATIONS_JAR").unwrap())).unwrap();
        let dump: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(std::env::var("FORMATIONS_DUMP").unwrap()).unwrap(),
        )
        .unwrap();
        let replaceable: BTreeSet<String> =
            serde_json::from_value(dump["replaceable"].clone()).unwrap();
        let replacements: BTreeMap<String, BTreeMap<String, String>> =
            serde_json::from_value(dump["replacements"].clone()).unwrap();
        let soil: BTreeMap<String, BTreeMap<String, String>> =
            serde_json::from_value(dump["soil"].clone()).unwrap();
        assert_eq!(tables.replaceable, replaceable);
        assert_eq!(tables.soil, soil);
        assert_eq!(tables.replacements, replacements);
    }
}

//! Forge Config API Port's NeoForge configs, which the host provides natively: the
//! `ModConfigSpec` builder a mod describes its options with, and `ConfigRegistry.register`,
//! which loads the TOML file, corrects it as `ModConfigSpec.correct` does and writes it as
//! NightConfig's `TomlWriter`, with Forge Config API Port's backups.

use super::{MODULE, Object, add, argument, constant};
use pumpkin_hybrid_compat::aot::general_runtime::{
    array_list, list_push, read_array, read_list, read_string, string,
};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

/// A spec's option: its comment, and its default with the range NeoForge's builder gives.
#[derive(Clone, Debug)]
struct Option_ {
    comment: Option<String>,
    kind: Kind,
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Int { default: i32, min: i32, max: i32 },
    Double { default: f64, min: f64, max: f64 },
    Bool { default: bool },
    /// `defineEnum`: the default's index in the enum's constants (the mod's objects) and names.
    Enum {
        default: usize,
        constants: &'static [i64],
        names: &'static [String],
    },
    /// `defineListAllowEmpty` of strings: the default and the mod's element validator.
    Strings {
        default: &'static [String],
        validator: i64,
    },
}

#[derive(Clone, Debug)]
enum SpecNode {
    Value(Option_),
    Level(Vec<(String, SpecNode)>),
}

/// A `ModConfigSpec` being built, then built: its tree, the comments of its levels and the
/// config it loaded.
#[derive(Default)]
struct Spec {
    root: Vec<(String, SpecNode)>,
    level_comments: HashMap<Vec<String>, String>,
    path: Vec<String>,
    comment: Vec<String>,
    loaded: Option<Table>,
}

static SPECS: Mutex<Vec<Spec>> = Mutex::new(Vec::new());

/// A TOML value as NightConfig reads it.
#[derive(Clone, Debug, PartialEq)]
enum Value {
    /// An `Integer` or, past its range, a `Long`.
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    Table(Table),
    /// What the host keeps as written: arrays, inline tables and dates.
    Raw(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Table {
    entries: Vec<(String, Value)>,
    comments: HashMap<String, String>,
}

impl Table {
    fn get(&self, key: &str) -> Option<&Value> {
        self.entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    fn put(&mut self, key: &str, value: Value) {
        match self.entries.iter_mut().find(|(k, _)| k == key) {
            Some(entry) => entry.1 = value,
            None => self.entries.push((key.to_owned(), value)),
        }
    }

    fn table_mut(&mut self, key: &str) -> Option<&mut Table> {
        self.entries
            .iter_mut()
            .find(|(k, _)| k == key)
            .and_then(|(_, v)| match v {
                Value::Table(table) => Some(table),
                _ => None,
            })
    }

    /// The table at `path`, made on the way as the parser does for a header.
    fn table_at(&mut self, path: &[String]) -> Option<&mut Table> {
        let Some((first, rest)) = path.split_first() else {
            return Some(self);
        };
        if self.get(first).is_none() {
            self.entries
                .push((first.clone(), Value::Table(Table::default())));
        }
        self.table_mut(first)?.table_at(rest)
    }
}

/// The builder of a spec, as `ModConfigSpec.Builder`, and what the getters of its values read.
fn with<R>(index: usize, f: impl FnOnce(&mut Spec) -> R) -> Option<R> {
    let mut specs = SPECS.lock().unwrap_or_else(PoisonError::into_inner);
    specs.get_mut(index).map(f)
}

fn define(index: usize, name: &str, kind: Kind) -> Option<i64> {
    // The kind may hold the mod's validator.
    pumpkin_hybrid_compat::aot::general_runtime::retain();
    let entry = with(index, |spec| {
        let comment = (!spec.comment.is_empty()).then(|| spec.comment.join("\n"));
        spec.comment.clear();
        let mut path = spec.path.clone();
        path.extend(name.split('.').map(str::to_owned));
        let option = Option_ { comment, kind };
        let (key, levels) = path.split_last()?;
        let mut level = &mut spec.root;
        for part in levels {
            if !level.iter().any(|(k, _)| k == part) {
                level.push((part.clone(), SpecNode::Level(Vec::new())));
            }
            level = match level.iter_mut().find(|(k, _)| k == part)? {
                (_, SpecNode::Level(children)) => children,
                _ => return None,
            };
        }
        level.push((key.clone(), SpecNode::Value(option)));
        Some(path)
    })??;
    Some(add(Object::ConfigValue(index, leak_path(entry))))
}

/// A value's path, kept with the process as the spec is.
fn leak_path(path: Vec<String>) -> &'static [String] {
    Box::leak(path.into_boxed_slice())
}

/// The server's side of the NeoForge config calls; `None` when the slot is not one of them.
#[allow(clippy::too_many_lines)]
pub(super) fn serve(
    module: &pumpkin_hybrid_compat::aot::general_runtime::GeneralModule,
    (class, name, descriptor): (&str, &str, &str),
    this: Option<Object>,
    arguments: &[i64],
) -> Option<Option<i64>> {
    let builder = || match this.clone() {
        Some(Object::ConfigBuilder(index)) => Some(index),
        _ => None,
    };
    let answer = match (class, name) {
        ("ModConfigSpec$Builder", "<init>") => {
            let mut specs = SPECS.lock().unwrap_or_else(PoisonError::into_inner);
            specs.push(Spec::default());
            let index = specs.len() - 1;
            drop(specs);
            Some(add(Object::ConfigBuilder(index)))
        }
        ("ModConfigSpec$Builder", "comment") => (|| {
            let index = builder()?;
            let lines = if descriptor.starts_with("([") {
                read_array(arguments[0])?
                    .into_iter()
                    .map(read_string)
                    .collect::<Option<Vec<_>>>()?
            } else {
                vec![read_string(arguments[0])?]
            };
            with(index, |spec| spec.comment.extend(lines))?;
            Some(add(Object::ConfigBuilder(index)))
        })(),
        ("ModConfigSpec$Builder", "push") => (|| {
            let index = builder()?;
            let name = read_string(arguments[0])?;
            with(index, |spec| {
                spec.path.extend(name.split('.').map(str::to_owned));
                if !spec.comment.is_empty() {
                    let comment = spec.comment.join("\n");
                    spec.level_comments.insert(spec.path.clone(), comment);
                    spec.comment.clear();
                }
            })?;
            Some(add(Object::ConfigBuilder(index)))
        })(),
        ("ModConfigSpec$Builder", "pop") => (|| {
            let index = builder()?;
            with(index, |spec| spec.path.pop())??;
            Some(add(Object::ConfigBuilder(index)))
        })(),
        // NeoForge adds the default and the range to the comment of a ranged value.
        ("ModConfigSpec$Builder", "defineInRange") => (|| {
            let index = builder()?;
            let name = read_string(arguments[0])?;
            let kind = match descriptor {
                "(Ljava/lang/String;III)Lnet/neoforged/neoforge/common/ModConfigSpec$IntValue;" => {
                    Kind::Int {
                        default: arguments[1] as i32,
                        min: arguments[2] as i32,
                        max: arguments[3] as i32,
                    }
                }
                "(Ljava/lang/String;DDD)Lnet/neoforged/neoforge/common/ModConfigSpec$DoubleValue;" => {
                    Kind::Double {
                        default: f64::from_bits(arguments[1] as u64),
                        min: f64::from_bits(arguments[2] as u64),
                        max: f64::from_bits(arguments[3] as u64),
                    }
                }
                _ => return None,
            };
            with(index, |spec| {
                spec.comment
                    .push(format!(" Default: {}", default_text(kind)));
                spec.comment.push(format!(" Range: {}", range_text(kind)));
            })?;
            define(index, &name, kind)
        })(),
        ("ModConfigSpec$Builder", "define")
            if descriptor
                == "(Ljava/lang/String;Z)Lnet/neoforged/neoforge/common/ModConfigSpec$BooleanValue;" =>
        {
            (|| {
                let index = builder()?;
                let name = read_string(arguments[0])?;
                define(
                    index,
                    &name,
                    Kind::Bool {
                        default: arguments[1] != 0,
                    },
                )
            })()
        }
        // `ConfigEnums.define`: the enum's constants and names, which NeoForge lists in the
        // comment; a value matches a name ignoring case (`EnumGetMethod.NAME_IGNORECASE`).
        ("ModConfigSpec$Builder", "defineEnum")
            if descriptor
                == "(Ljava/lang/String;Ljava/lang/Enum;[Ljava/lang/Object;[Ljava/lang/String;)Lnet/neoforged/neoforge/common/ModConfigSpec$EnumValue;" =>
        {
            (|| {
                let index = builder()?;
                let name = read_string(arguments[0])?;
                let constants = read_array(arguments[2])?;
                let names = read_array(arguments[3])?
                    .into_iter()
                    .map(read_string)
                    .collect::<Option<Vec<_>>>()?;
                let default = constants.iter().position(|&c| c == arguments[1])?;
                with(index, |spec| {
                    spec.comment.push(format!(" Allowed Values: {}", names.join(", ")));
                })?;
                let kind = Kind::Enum {
                    default,
                    constants: Box::leak(constants.into_boxed_slice()),
                    names: Box::leak(names.into_boxed_slice()),
                };
                define(index, &name, kind)
            })()
        }
        // `defineListAllowEmpty(path, default, newElement, validator)` with the default made
        // once, as NeoForge asks its supplier for each correction of the same list.
        ("ModConfigSpec$Builder", "defineListAllowEmpty")
            if descriptor.starts_with("(Ljava/util/List;Ljava/util/function/Supplier;") =>
        {
            (|| {
                let index = builder()?;
                let path = read_list(arguments[0])?
                    .into_iter()
                    .map(read_string)
                    .collect::<Option<Vec<_>>>()?
                    .join(".");
                let made = module.run_lambda(arguments[1], &[])?.ok()?;
                let (0, list) = made else {
                    return None;
                };
                let default = read_list(list)?
                    .into_iter()
                    .map(read_string)
                    .collect::<Option<Vec<_>>>()?;
                let kind = Kind::Strings {
                    default: Box::leak(default.into_boxed_slice()),
                    validator: arguments[3],
                };
                define(index, &path, kind)
            })()
        }
        // `build()`, which `configure` also ends with.
        ("ModConfigSpec$Builder", "build") => builder().map(|index| add(Object::ConfigSpec(index))),
        // `worldRestart()` only marks the next value for the client's config screen.
        ("ModConfigSpec$Builder", "worldRestart") => builder().map(|index| add(Object::ConfigBuilder(index))),
        // `configure(f)`: `f` builds the mod's object on the builder, then the spec is built.
        ("ModConfigSpec$Builder", "configure") => (|| {
            let index = builder()?;
            // Run from a `<clinit>`, the object goes to a static: it is made to last.
            let builder = add(Object::ConfigBuilder(index));
            let made = module
                .in_permanent_arena(|| module.run_lambda(arguments[0], &[builder]))
                .ok()??;
            let made = match made {
                Ok((0, value)) => value,
                _ => return None,
            };
            Some(add(Object::Pair(made, add(Object::ConfigSpec(index)))))
        })(),
        ("Pair", "getLeft" | "getRight") => match this? {
            Object::Pair(left, right) => Some(if name == "getLeft" { left } else { right }),
            _ => None,
        },
        ("ModConfigSpec" | "IConfigSpec", "instanceof") => {
            Some(matches!(this, Some(Object::ConfigSpec(_))).into())
        }
        ("ConfigRegistry", "static.INSTANCE") => Some(constant(Object::ConfigRegistry, |known| {
            matches!(known, Object::ConfigRegistry)
        })),
        ("ModConfig$Type", field) if field.starts_with("static.") => {
            let kind: &'static str = match &field[7..] {
                "STARTUP" => "STARTUP",
                "COMMON" => "COMMON",
                "CLIENT" => "CLIENT",
                "SERVER" => "SERVER",
                // NeoForge's: a common config the client also gets.
                "SYNCED" => "SYNCED",
                _ => return Some(None),
            };
            Some(constant(
                Object::ConfigType(kind),
                |known| matches!(known, Object::ConfigType(other) if *other == kind),
            ))
        }
        // Forge Config API Port loads a startup or common config as it is registered; client
        // and server configs load later, which the host does not do yet.
        // Forge Config API Port fires `Reloading` when a config file changes while the server
        // runs; Pumpkin watches no config file, so its listeners never run, as on a server
        // whose files nobody edits.
        ("ModConfigEventsHelper", "getReloadingEvent") => Some(add(Object::Inert)),
        // `register(modId, type, spec[, file])`. On Fabric a common config loads as it is
        // registered too, there being no later loading stage; its file is `modId-common.toml`.
        ("ConfigRegistry", "register") if matches!(arguments.len(), 3 | 4) => (|| {
            let (Some(Object::ConfigType(kind @ ("STARTUP" | "COMMON"))), Some(Object::ConfigSpec(index))) =
                (argument(arguments[1]), argument(arguments[2]))
            else {
                return None;
            };
            let file = match arguments.get(3) {
                Some(&file) => read_string(file)?,
                None => format!("{}-{}.toml", read_string(arguments[0])?, kind.to_lowercase()),
            };
            let folder = std::env::current_dir().ok()?;
            let table = load(
                index,
                &folder.join("config"),
                &folder.join("defaultconfigs"),
                &file,
            )?;
            with(index, |spec| spec.loaded = Some(table))?;
            Some(if arguments.len() == 3 { 0 } else { add(Object::ModConfig) })
        })(),
        // NeoForge's `ModContainer.registerConfig(type, spec[, file])`: a startup, common or
        // synced config loads as it is registered, from `config/modId-type.toml`.
        ("ModContainer", "registerConfig") if matches!(arguments.len(), 2 | 3) => (|| {
            let Some(Object::NeoContainer(modid)) = this.clone() else { return None };
            let (Some(Object::ConfigType(kind @ ("STARTUP" | "COMMON" | "SYNCED"))), Some(Object::ConfigSpec(index))) =
                (argument(arguments[0]), argument(arguments[1]))
            else {
                return None;
            };
            let file = match arguments.get(2) {
                Some(&file) => read_string(file)?,
                None => format!("{modid}-{}.toml", kind.to_lowercase()),
            };
            let folder = std::env::current_dir().ok()?;
            let table = load(index, &folder.join("config"), &folder.join("defaultconfigs"), &file)?;
            with(index, |spec| spec.loaded = Some(table))?;
            Some(0)
        })(),
        ("ModConfigSpec$IntValue", "getAsInt" | "get")
        | ("ModConfigSpec$EnumValue", "get")
        | ("ModConfigSpec$DoubleValue", "getAsDouble" | "get")
        | ("ModConfigSpec$BooleanValue", "getAsBoolean" | "get")
        | ("ModConfigSpec$ConfigValue", "get") => (|| {
            let Some(Object::ConfigValue(index, path)) = this.clone() else {
                return None;
            };
            let value = with(index, |spec| {
                let mut table = spec.loaded.as_ref()?;
                let (key, levels) = path.split_last()?;
                for level in levels {
                    table = match table.get(level)? {
                        Value::Table(inner) => inner,
                        _ => return None,
                    };
                }
                table.get(key).cloned()
            })??;
            // `get()` returns the value boxed, as the generic `ConfigValue<T>`'s does.
            let boxed = descriptor.ends_with(")Ljava/lang/Object;");
            match (name, value) {
                ("get", Value::Int(n)) if boxed => {
                    Some(pumpkin_hybrid_compat::aot::general_runtime::integer(i32::try_from(n).ok()?))
                }
                ("get", Value::Float(d)) if boxed => pumpkin_hybrid_compat::aot::general_runtime::double(d),
                ("get", Value::Bool(b)) if boxed => pumpkin_hybrid_compat::aot::general_runtime::boolean(b),
                ("getAsInt" | "get", Value::Int(n)) if class == "ModConfigSpec$IntValue" => {
                    Some(i64::from(i32::try_from(n).ok()?))
                }
                ("getAsDouble" | "get", Value::Float(d)) => Some(d.to_bits() as i64),
                ("getAsBoolean" | "get", Value::Bool(b)) => Some(i64::from(b)),
                ("get", value) => match option_kind(index, path)? {
                    Kind::Enum { constants, names, .. } => {
                        let Value::Str(text) = value else { return None };
                        let at = names.iter().position(|n| n.eq_ignore_ascii_case(&text))?;
                        Some(constants[at])
                    }
                    Kind::Strings { .. } => {
                        let list = array_list()?;
                        for element in strings(&value)? {
                            list_push(list, string(&element))?;
                        }
                        Some(list)
                    }
                    _ => None,
                },
                _ => None,
            }
        })(),
        _ => return None,
    };
    Some(answer)
}

fn default_text(kind: Kind) -> String {
    match kind {
        Kind::Int { default, .. } => default.to_string(),
        Kind::Double { default, .. } => java_double(default),
        Kind::Bool { default } => default.to_string(),
        Kind::Enum { default, names, .. } => names[default].clone(),
        Kind::Strings { default, .. } => array_text(default),
    }
}

/// `ModConfigSpec.Range.toString`: `> min` up to `Integer.MAX_VALUE`, `< max` from its minimum.
fn range_text(kind: Kind) -> String {
    match kind {
        Kind::Int { min, max, .. } if max == i32::MAX => format!("> {min}"),
        Kind::Int { min, max, .. } if min == i32::MIN => format!("< {max}"),
        Kind::Int { min, max, .. } => format!("{min} ~ {max}"),
        Kind::Double { min, max, .. } => format!("{} ~ {}", java_double(min), java_double(max)),
        Kind::Bool { .. } | Kind::Enum { .. } | Kind::Strings { .. } => String::new(),
    }
}

/// `Double.toString`: the shortest digits, plain from 10⁻³ to 10⁷ and as `d.dddE±n` outside.
fn java_double(value: f64) -> String {
    if value.is_nan() {
        return "NaN".into();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    if value == 0.0 {
        return if value.is_sign_negative() {
            "-0.0"
        } else {
            "0.0"
        }
        .into();
    }
    let magnitude = value.abs();
    if (1e-3..1e7).contains(&magnitude) {
        let text = format!("{value:?}");
        return if text.contains('.') {
            text
        } else {
            format!("{text}.0")
        };
    }
    let scientific = format!("{value:e}");
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let mantissa = if mantissa.contains('.') {
        mantissa.to_owned()
    } else {
        format!("{mantissa}.0")
    };
    format!("{mantissa}E{exponent}")
}

/// `ConfigTracker.loadConfig`: the file read and corrected with a backup, made from the spec
/// (or `defaultconfigs/`) when missing, and recreated when it does not parse.
fn load(index: usize, folder: &Path, defaults: &Path, file: &str) -> Option<Table> {
    let path = folder.join(file);
    let spec = with(index, |spec| {
        (spec.root.clone(), spec.level_comments.clone())
    })?;
    match fs::read_to_string(&path) {
        Ok(text) => match parse(&text) {
            Some(mut table) => {
                if !correct(&spec.0, &spec.1, &mut table, &mut Vec::new(), true) {
                    tracing::warn!(
                        "Configuration file {} is not correct. Correcting",
                        path.display()
                    );
                    back_up(&path);
                    correct(&spec.0, &spec.1, &mut table, &mut Vec::new(), false);
                    fs::write(&path, write(&table)).ok()?;
                }
                Some(table)
            }
            None => {
                tracing::warn!("Failed to load config {file}. Attempting to recreate");
                back_up(&path);
                fs::remove_file(&path).ok()?;
                set_up(&spec, &path, &defaults.join(file))
            }
        },
        Err(_) => set_up(&spec, &path, &defaults.join(file)),
    }
}

fn set_up(
    spec: &(Vec<(String, SpecNode)>, HashMap<Vec<String>, String>),
    path: &Path,
    default: &Path,
) -> Option<Table> {
    fs::create_dir_all(path.parent()?).ok()?;
    if default.is_file() {
        fs::copy(default, path).ok()?;
    } else {
        let mut table = Table::default();
        correct(&spec.0, &spec.1, &mut table, &mut Vec::new(), false);
        fs::write(path, write(&table)).ok()?;
    }
    parse(&fs::read_to_string(path).ok()?)
}

/// Forge Config API Port's backups: `name-1.toml.bak` is the newest, up to five.
fn back_up(path: &Path) {
    let (Some(folder), Some(stem), Some(extension)) = (
        path.parent(),
        path.file_stem().and_then(|s| s.to_str()),
        path.extension().and_then(|s| s.to_str()),
    ) else {
        return;
    };
    let backup = |i: u32| -> PathBuf { folder.join(format!("{stem}-{i}.{extension}.bak")) };
    for i in (1..=5).rev() {
        if backup(i).exists() {
            if i >= 5 {
                let _ = fs::remove_file(backup(i));
            } else {
                let _ = fs::rename(backup(i), backup(i + 1));
            }
        }
    }
    let _ = fs::copy(path, backup(1));
}

/// `ModConfigSpec.correct`: values that fail their option go to its correction, comments to
/// the spec's, missing keys are added at the end and unknown ones removed. With `dry`, only
/// whether the table is correct.
fn correct(
    spec: &[(String, SpecNode)],
    levels: &HashMap<Vec<String>, String>,
    table: &mut Table,
    path: &mut Vec<String>,
    dry: bool,
) -> bool {
    let normalize = |s: &Option<String>| s.as_ref().map(|s| s.replace("\r\n", "\n"));
    for (key, node) in spec {
        path.push(key.clone());
        match node {
            SpecNode::Level(children) => {
                if !matches!(table.get(key), Some(Value::Table(_))) {
                    if dry {
                        return false;
                    }
                    table.put(key, Value::Table(Table::default()));
                }
                let inner = table.table_mut(key).expect("table just put");
                if !correct(children, levels, inner, path, dry) && dry {
                    return false;
                }
                let wanted = levels.get(path.as_slice()).cloned();
                if normalize(&table.comments.get(key).cloned()) != normalize(&wanted) {
                    if dry {
                        return false;
                    }
                    set_comment(table, key, wanted);
                }
            }
            SpecNode::Value(option) => {
                let value = table.get(key).cloned();
                if !test(option.kind, value.as_ref()) {
                    if dry {
                        return false;
                    }
                    table.put(key, fix(option.kind, value));
                }
                if normalize(&table.comments.get(key).cloned()) != normalize(&option.comment) {
                    if dry {
                        return false;
                    }
                    set_comment(table, key, option.comment.clone());
                }
            }
        }
        path.pop();
    }
    let unknown: Vec<String> = table
        .entries
        .iter()
        .map(|(k, _)| k.clone())
        .filter(|k| !spec.iter().any(|(s, _)| s == k))
        .collect();
    if !unknown.is_empty() {
        if dry {
            return false;
        }
        table.entries.retain(|(k, _)| !unknown.contains(k));
        for key in unknown {
            table.comments.remove(&key);
        }
    }
    true
}

fn set_comment(table: &mut Table, key: &str, comment: Option<String>) {
    match comment {
        Some(comment) => table.comments.insert(key.to_owned(), comment),
        None => table.comments.remove(key),
    };
}

fn number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Int(n) => Some(*n as f64),
        Value::Float(d) => Some(*d),
        _ => None,
    }
}

/// `Range.test` compares any number by its `double`; a boolean must be one.
fn test(kind: Kind, value: Option<&Value>) -> bool {
    match kind {
        Kind::Int { min, max, .. } => {
            number(value).is_some_and(|n| f64::from(min) <= n && n <= f64::from(max))
        }
        Kind::Double { min, max, .. } => number(value).is_some_and(|n| min <= n && n <= max),
        Kind::Bool { .. } => matches!(value, Some(Value::Bool(_))),
        Kind::Enum { names, .. } => matches!(value, Some(Value::Str(text))
            if names.iter().any(|n| n.eq_ignore_ascii_case(text))),
        // Each element a string the mod's validator accepts.
        Kind::Strings { validator, .. } => value.and_then(strings).is_some_and(|elements| {
            elements.iter().all(|element| {
                MODULE.get().is_some_and(|module| {
                    matches!(module.run_lambda(validator, &[string(element)]), Some(Ok((0, accepted))) if accepted != 0)
                })
            })
        }),
    }
}

/// `Range.correct`: a number out of range goes to the bound it passed, anything else to the
/// default; a boolean goes to its default.
fn fix(kind: Kind, value: Option<Value>) -> Value {
    let n = number(value.as_ref());
    match kind {
        Kind::Int { default, min, max } => match n {
            Some(n) if n < f64::from(min) => Value::Int(min.into()),
            Some(n) if n > f64::from(max) => Value::Int(max.into()),
            Some(_) => value.expect("a number"),
            None => Value::Int(default.into()),
        },
        Kind::Double { default, min, max } => match n {
            Some(n) if n < min => Value::Float(min),
            Some(n) if n > max => Value::Float(max),
            Some(_) => value.expect("a number"),
            None => Value::Float(default),
        },
        Kind::Bool { default } => Value::Bool(default),
        Kind::Enum { default, names, .. } => Value::Str(names[default].clone()),
        Kind::Strings { default, .. } => Value::Raw(array_text(default)),
    }
}

/// The option a value's getter reads, from its spec.
fn option_kind(index: usize, path: &[String]) -> Option<Kind> {
    with(index, |spec| {
        let (key, levels) = path.split_last()?;
        let mut level = &spec.root;
        for part in levels {
            level = match level.iter().find(|(k, _)| k == part)? {
                (_, SpecNode::Level(children)) => children,
                _ => return None,
            };
        }
        match level.iter().find(|(k, _)| k == key)? {
            (_, SpecNode::Value(option)) => Some(option.kind),
            _ => None,
        }
    })?
}

/// NightConfig's array of strings on one line: `["a", "b"]`.
fn array_text(elements: &[String]) -> String {
    let quoted: Vec<String> = elements.iter().map(|e| basic(e)).collect();
    format!("[{}]", quoted.join(", "))
}

/// The strings of an array kept as written, `None` when it holds anything else.
fn strings(value: &Value) -> Option<Vec<String>> {
    let Value::Raw(text) = value else { return None };
    let mut rest = text.strip_prefix('[')?.trim_start();
    let mut out = Vec::new();
    loop {
        if let Some(after) = rest.strip_prefix(']') {
            return after.trim().is_empty().then_some(out);
        }
        let (element, after) = parse_string(rest)?;
        out.push(element);
        rest = after.trim_start();
        if let Some(after) = rest.strip_prefix(',') {
            rest = after.trim_start();
        } else if !rest.starts_with(']') {
            return None;
        }
    }
}

/// NightConfig's `TomlWriter` with its defaults: tabs, `\n`, bare keys when they can be, a
/// level with only tables and no comment skipped, and a blank line before and between tables.
fn write(table: &Table) -> String {
    let mut out = String::new();
    write_table(table, None, false, &mut Vec::new(), -1, &mut out);
    out
}

fn write_table(
    table: &Table,
    comment: Option<&str>,
    header: bool,
    path: &mut Vec<String>,
    level: i32,
    out: &mut String,
) {
    let simples: Vec<&(String, Value)> = table
        .entries
        .iter()
        .filter(|(_, v)| !matches!(v, Value::Table(_)))
        .collect();
    let tables: Vec<&(String, Value)> = table
        .entries
        .iter()
        .filter(|(_, v)| matches!(v, Value::Table(_)))
        .collect();
    let comment = comment.unwrap_or("");
    let skipped = comment.is_empty() && simples.is_empty() && !tables.is_empty();
    let level = if skipped {
        level + 1
    } else {
        if !comment.is_empty() {
            write_comment(comment, level, out);
        }
        if header {
            indent(level, out);
            out.push('[');
            out.push_str(&path.iter().map(|k| key(k)).collect::<Vec<_>>().join("."));
            out.push_str("]\n");
        }
        let inner = level + 1;
        for (name, value) in &simples {
            if let Some(comment) = table.comments.get(name) {
                write_comment(comment, inner, out);
            }
            indent(inner, out);
            out.push_str(&key(name));
            out.push_str(" = ");
            out.push_str(&value_text(value));
            out.push('\n');
        }
        if !tables.is_empty() {
            out.push('\n');
        }
        inner
    };
    for (i, (name, value)) in tables.iter().enumerate() {
        let Value::Table(inner) = value else { continue };
        path.push(name.clone());
        write_table(
            inner,
            table.comments.get(name).map(String::as_str),
            true,
            path,
            level,
            out,
        );
        path.pop();
        if i + 1 < tables.len() {
            out.push('\n');
        }
    }
}

fn indent(level: i32, out: &mut String) {
    for _ in 0..level.max(0) {
        out.push('\t');
    }
}

fn write_comment(comment: &str, level: i32, out: &mut String) {
    for line in comment.split('\n') {
        indent(level, out);
        out.push('#');
        out.push_str(line.strip_suffix('\r').unwrap_or(line));
        out.push('\n');
    }
}

fn key(name: &str) -> String {
    let bare = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if bare { name.to_owned() } else { basic(name) }
}

/// A basic TOML string, with the escapes NightConfig writes.
fn basic(text: &str) -> String {
    let mut out = String::from('"');
    for c in text.chars() {
        match c {
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.push_str(&format!("\\u{:04X}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn value_text(value: &Value) -> String {
    match value {
        Value::Int(n) => n.to_string(),
        Value::Float(d) if d.is_nan() => "nan".into(),
        Value::Float(d) if d.is_infinite() => if *d > 0.0 { "+inf" } else { "-inf" }.into(),
        Value::Float(d) => java_double(*d),
        Value::Bool(b) => b.to_string(),
        Value::Str(s) => basic(s),
        Value::Raw(raw) => raw.clone(),
        Value::Table(_) => String::new(),
    }
}

/// NightConfig's `TomlParser` for what config files hold: comments before a key or a table
/// (and after its value on the same line) are its comment; tables by header, dotted keys,
/// basic and literal strings, numbers and booleans. Arrays, inline tables and dates are kept
/// as written. `None` for what does not parse.
// shortcut: multiline strings do not parse, so such a file is recreated; NightConfig reads
// them. Add them when a mod's config has one.
fn parse(text: &str) -> Option<Table> {
    let mut root = Table::default();
    let mut current: Vec<String> = Vec::new();
    let mut pending: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim_matches(|c| c == ' ' || c == '\t');
        if line.is_empty() {
            continue;
        }
        if let Some(comment) = line.strip_prefix('#') {
            pending.push(comment.to_owned());
            continue;
        }
        if let Some(rest) = line.strip_prefix('[') {
            let (inside, after) = split_header(rest)?;
            let path = dotted(inside)?;
            let (parent, last) = path.split_at(path.len() - 1);
            let table = root.table_at(parent)?;
            if table.get(&last[0]).is_some() {
                return None;
            }
            table
                .entries
                .push((last[0].clone(), Value::Table(Table::default())));
            if !pending.is_empty() {
                table.comments.insert(last[0].clone(), pending.join("\n"));
                pending.clear();
            }
            let after = after.trim();
            if let Some(comment) = after.strip_prefix('#') {
                pending.push(comment.to_owned());
            } else if !after.is_empty() {
                return None;
            }
            current = path;
            continue;
        }
        let (name, rest) = line.split_once('=')?;
        let path = dotted(name.trim())?;
        let (value, after) = parse_value(rest.trim_start())?;
        let after = after.trim_start();
        if let Some(comment) = after.strip_prefix('#') {
            pending.push(comment.to_owned());
        } else if !after.is_empty() {
            return None;
        }
        let mut full = current.clone();
        full.extend(path);
        let (parent, last) = full.split_at(full.len() - 1);
        let table = root.table_at(parent)?;
        if table.get(&last[0]).is_some() {
            return None;
        }
        table.entries.push((last[0].clone(), value));
        if !pending.is_empty() {
            table.comments.insert(last[0].clone(), pending.join("\n"));
            pending.clear();
        }
    }
    Some(root)
}

fn split_header(rest: &str) -> Option<(&str, &str)> {
    let mut quoted = None;
    for (i, c) in rest.char_indices() {
        match (quoted, c) {
            (None, '"' | '\'') => quoted = Some(c),
            (Some(q), c) if c == q => quoted = None,
            (None, ']') => return Some((&rest[..i], &rest[i + 1..])),
            _ => {}
        }
    }
    None
}

/// A dotted key: bare parts, or basic or literal strings.
fn dotted(text: &str) -> Option<Vec<String>> {
    let mut parts = Vec::new();
    let mut rest = text.trim();
    loop {
        let (part, after) = if rest.starts_with('"') || rest.starts_with('\'') {
            let (value, after) = parse_string(rest)?;
            (value, after)
        } else {
            let end = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
                .unwrap_or(rest.len());
            if end == 0 {
                return None;
            }
            (rest[..end].to_owned(), &rest[end..])
        };
        parts.push(part);
        let after = after.trim_start();
        if after.is_empty() {
            return Some(parts);
        }
        rest = after.strip_prefix('.')?.trim_start();
    }
}

fn parse_string(text: &str) -> Option<(String, &str)> {
    if let Some(rest) = text.strip_prefix('\'') {
        let end = rest.find('\'')?;
        return Some((rest[..end].to_owned(), &rest[end + 1..]));
    }
    let rest = text.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Some((out, &rest[i + 1..])),
            '\\' => {
                let (_, escaped) = chars.next()?;
                match escaped {
                    'b' => out.push('\u{8}'),
                    't' => out.push('\t'),
                    'n' => out.push('\n'),
                    'f' => out.push('\u{c}'),
                    'r' => out.push('\r'),
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    'u' | 'U' => {
                        let count = if escaped == 'u' { 4 } else { 8 };
                        let hex: String = (0..count)
                            .filter_map(|_| chars.next().map(|(_, c)| c))
                            .collect();
                        out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                    }
                    _ => return None,
                }
            }
            c => out.push(c),
        }
    }
    None
}

fn parse_value(text: &str) -> Option<(Value, &str)> {
    if text.starts_with("\"\"\"") || text.starts_with("'''") {
        return None;
    }
    if text.starts_with('"') || text.starts_with('\'') {
        let (value, after) = parse_string(text)?;
        return Some((Value::Str(value), after));
    }
    if text.starts_with('[') || text.starts_with('{') {
        let (open, close) = if text.starts_with('[') {
            ('[', ']')
        } else {
            ('{', '}')
        };
        let mut depth = 0;
        let mut quoted = None;
        for (i, c) in text.char_indices() {
            match (quoted, c) {
                (None, '"' | '\'') => quoted = Some(c),
                (Some(q), c) if c == q => quoted = None,
                (None, c) if c == open => depth += 1,
                (None, c) if c == close => {
                    depth -= 1;
                    if depth == 0 {
                        return Some((Value::Raw(text[..=i].to_owned()), &text[i + 1..]));
                    }
                }
                _ => {}
            }
        }
        return None;
    }
    let end = text
        .find(|c: char| c == ' ' || c == '\t' || c == '#')
        .unwrap_or(text.len());
    let (word, after) = text.split_at(end);
    let value = match word {
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        "inf" | "+inf" => Value::Float(f64::INFINITY),
        "-inf" => Value::Float(f64::NEG_INFINITY),
        "nan" | "+nan" | "-nan" => Value::Float(f64::NAN),
        _ => number_value(word)?,
    };
    Some((value, after))
}

/// TOML integers (with `_`, and `0x`, `0o`, `0b`) and floats; dates are kept as written.
fn number_value(word: &str) -> Option<Value> {
    let clean = word.replace('_', "");
    for (prefix, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if let Some(digits) = clean.strip_prefix(prefix) {
            return i64::from_str_radix(digits, radix).ok().map(Value::Int);
        }
    }
    let bytes = word.as_bytes();
    if word.contains(':') || (bytes.len() >= 10 && bytes[4] == b'-' && bytes[7] == b'-') {
        return Some(Value::Raw(word.to_owned()));
    }
    if clean.contains(['.', 'e', 'E']) {
        return clean.parse::<f64>().ok().map(Value::Float);
    }
    if let Ok(value) = clean.parse::<i64>() {
        return Some(Value::Int(value));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_doubles_as_java() {
        assert_eq!(java_double(1.0), "1.0");
        assert_eq!(java_double(0.75), "0.75");
        assert_eq!(java_double(1e7), "1.0E7");
        assert_eq!(java_double(1.5e-4), "1.5E-4");
        assert_eq!(java_double(123456.5), "123456.5");
    }

    #[test]
    fn reads_back_what_it_writes() {
        let mut table = Table::default();
        let mut inner = Table::default();
        inner.entries.push(("max_xp".into(), Value::Int(1395)));
        inner
            .comments
            .insert("max_xp".into(), " Default: 1395\n Range: > 1".into());
        inner.entries.push(("ratio".into(), Value::Float(1.0)));
        table
            .entries
            .push(("Default item components".into(), Value::Table(inner)));
        table
            .comments
            .insert("Default item components".into(), "Top".into());
        let text = write(&table);
        assert_eq!(
            text,
            "#Top\n[\"Default item components\"]\n\t# Default: 1395\n\t# Range: > 1\n\tmax_xp = 1395\n\tratio = 1.0\n"
        );
        assert_eq!(parse(&text), Some(table));
    }
}

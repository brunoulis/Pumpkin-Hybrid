//! Bukkit's `YamlConfiguration` as the server keeps it for a plugin: a tree of ordered
//! sections (`MemorySection` keeps a `LinkedHashMap`), read from YAML and written back as
//! SnakeYAML does with Bukkit's options (block style, an indent of 2, lists at their key's
//! indent).

use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub enum Yaml {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    List(Vec<Yaml>),
    Section(Vec<(String, Yaml)>),
}

impl<'de> Deserialize<'de> for Yaml {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Tree;
        impl<'de> Visitor<'de> for Tree {
            type Value = Yaml;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("YAML")
            }
            fn visit_bool<E>(self, value: bool) -> Result<Yaml, E> {
                Ok(Yaml::Bool(value))
            }
            fn visit_i64<E>(self, value: i64) -> Result<Yaml, E> {
                Ok(Yaml::Int(value))
            }
            fn visit_u64<E>(self, value: u64) -> Result<Yaml, E> {
                Ok(i64::try_from(value).map_or(Yaml::Float(value as f64), Yaml::Int))
            }
            fn visit_f64<E>(self, value: f64) -> Result<Yaml, E> {
                Ok(Yaml::Float(value))
            }
            fn visit_str<E>(self, value: &str) -> Result<Yaml, E> {
                Ok(Yaml::Str(value.to_owned()))
            }
            fn visit_string<E>(self, value: String) -> Result<Yaml, E> {
                Ok(Yaml::Str(value))
            }
            fn visit_unit<E>(self) -> Result<Yaml, E> {
                Ok(Yaml::Null)
            }
            fn visit_none<E>(self) -> Result<Yaml, E> {
                Ok(Yaml::Null)
            }
            fn visit_some<D: Deserializer<'de>>(self, inner: D) -> Result<Yaml, D::Error> {
                Yaml::deserialize(inner)
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Yaml, A::Error> {
                let mut list = Vec::new();
                while let Some(item) = items.next_element()? {
                    list.push(item);
                }
                Ok(Yaml::List(list))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Yaml, A::Error> {
                let mut section: Vec<(String, Yaml)> = Vec::new();
                // A key as its text: `y` is a key, not YAML 1.1's `true`.
                while let Some((key, value)) = entries.next_entry::<String, Yaml>()? {
                    match section.iter_mut().find(|(known, _)| *known == key) {
                        Some(entry) => entry.1 = value,
                        None => section.push((key, value)),
                    }
                }
                Ok(Yaml::Section(section))
            }
        }
        deserializer.deserialize_any(Tree)
    }
}

/// Java's `Double.toString` for the values a configuration holds.
pub fn java_double(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    let magnitude = value.abs();
    if magnitude == 0.0 || (1e-3..1e7).contains(&magnitude) {
        let text = format!("{value:?}");
        return if text.contains('.') { text } else { format!("{text}.0") };
    }
    // Scientific: `1.0E7`, `1.234E-5`.
    let text = format!("{value:e}");
    let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
    let mantissa = if mantissa.contains('.') { mantissa.to_owned() } else { format!("{mantissa}.0") };
    format!("{mantissa}E{exponent}")
}

impl Yaml {
    /// The whole document of `text`; an empty one is an empty section.
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.trim().is_empty() {
            return Ok(Self::Section(Vec::new()));
        }
        match serde_saphyr::from_str::<Yaml>(text).map_err(|error| error.to_string())? {
            Self::Null => Ok(Self::Section(Vec::new())),
            section @ Self::Section(_) => Ok(section),
            _ => Err("el documento no es un mapa".to_owned()),
        }
    }

    /// `toString()` of a scalar, as Bukkit's `getString` of a non-string.
    pub fn scalar_text(&self) -> Option<String> {
        Some(match self {
            Self::Bool(value) => value.to_string(),
            Self::Int(value) => value.to_string(),
            Self::Float(value) => java_double(*value),
            Self::Str(value) => value.clone(),
            _ => return None,
        })
    }

    /// The value at a `.`-separated path.
    pub fn get(&self, path: &str) -> Option<&Yaml> {
        if path.is_empty() {
            return Some(self);
        }
        let mut current = self;
        for key in path.split('.') {
            let Self::Section(entries) = current else {
                return None;
            };
            current = &entries.iter().find(|(known, _)| known == key)?.1;
        }
        Some(current)
    }

    /// `set(path, value)`: creates the sections on the way; `None` removes the key.
    pub fn set(&mut self, path: &str, value: Option<Yaml>) {
        let mut keys: Vec<&str> = path.split('.').collect();
        let last = keys.pop().unwrap_or_default();
        let mut current = self;
        for key in keys {
            let Self::Section(entries) = current else {
                return;
            };
            let at = match entries.iter().position(|(known, _)| known == key) {
                Some(at) => at,
                None if value.is_none() => return,
                None => {
                    entries.push((key.to_owned(), Self::Section(Vec::new())));
                    entries.len() - 1
                }
            };
            if !matches!(entries[at].1, Self::Section(_)) {
                if value.is_none() {
                    return;
                }
                entries[at].1 = Self::Section(Vec::new());
            }
            current = &mut entries[at].1;
        }
        let Self::Section(entries) = current else {
            return;
        };
        match (entries.iter().position(|(known, _)| known == last), value) {
            (Some(at), Some(value)) => entries[at].1 = value,
            (Some(at), None) => {
                entries.remove(at);
            }
            (None, Some(value)) => entries.push((last.to_owned(), value)),
            (None, None) => {}
        }
    }

    /// `getKeys(deep)` of the section: its keys, and with `deep` those of its subsections
    /// as paths, each after its parent.
    pub fn keys(&self, deep: bool) -> Vec<String> {
        let mut found = Vec::new();
        if let Self::Section(entries) = self {
            for (key, value) in entries {
                found.push(key.clone());
                if deep && let Self::Section(_) = value {
                    found.extend(value.keys(true).into_iter().map(|child| format!("{key}.{child}")));
                }
            }
        }
        found
    }

    /// The document as `saveToString` writes it.
    pub fn dump(&self) -> String {
        let mut out = String::new();
        match self {
            Self::Section(entries) if entries.is_empty() => out.push_str("{}\n"),
            Self::Section(entries) => write_section(&mut out, entries, 0),
            other => {
                out.push_str(&scalar(other));
                out.push('\n');
            }
        }
        out
    }
}

fn write_section(out: &mut String, entries: &[(String, Yaml)], indent: usize) {
    for (key, value) in entries {
        out.push_str(&" ".repeat(indent));
        out.push_str(&quoted(key));
        out.push(':');
        write_value(out, value, indent);
    }
}

fn write_value(out: &mut String, value: &Yaml, indent: usize) {
    match value {
        Yaml::Section(entries) if !entries.is_empty() => {
            out.push('\n');
            write_section(out, entries, indent + 2);
        }
        Yaml::List(items) if !items.is_empty() => {
            out.push('\n');
            for item in items {
                out.push_str(&" ".repeat(indent));
                out.push('-');
                match item {
                    Yaml::Section(entries) if !entries.is_empty() => {
                        // The first entry follows the dash; the rest line up with it.
                        let mut nested = String::new();
                        write_section(&mut nested, entries, indent + 2);
                        out.push(' ');
                        out.push_str(nested.trim_start());
                    }
                    other => {
                        out.push(' ');
                        out.push_str(&scalar(other));
                        out.push('\n');
                    }
                }
            }
        }
        other => {
            out.push(' ');
            out.push_str(&scalar(other));
            out.push('\n');
        }
    }
}

fn scalar(value: &Yaml) -> String {
    match value {
        Yaml::Null => "null".to_owned(),
        Yaml::Str(text) => quoted(text),
        Yaml::Section(_) => "{}".to_owned(),
        Yaml::List(_) => "[]".to_owned(),
        other => other.scalar_text().unwrap_or_default(),
    }
}

/// A string as SnakeYAML writes it: plain when it reads back as the same string, else in
/// single quotes, or double quotes when it has a line break or a control character.
fn quoted(text: &str) -> String {
    if text.chars().any(|c| c.is_control()) {
        let mut out = String::from("\"");
        for c in text.chars() {
            match c {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\t' => out.push_str("\\t"),
                '\r' => out.push_str("\\r"),
                c if c.is_control() => out.push_str(&format!("\\x{:02X}", c as u32)),
                c => out.push(c),
            }
        }
        out.push('"');
        return out;
    }
    if plain(text) {
        text.to_owned()
    } else {
        format!("'{}'", text.replace('\'', "''"))
    }
}

/// Whether SnakeYAML writes the string plain: it is not empty, starts with no indicator,
/// has no `: ` or ` #`, has no space at its ends and resolves to no other type (YAML 1.1).
fn plain(text: &str) -> bool {
    let Some(first) = text.chars().next() else {
        return false;
    };
    if "-?:,[]{}#&*!|>'\"%@`".contains(first) {
        // `-`, `?` and `:` may start a plain scalar when no space follows.
        let next = text.chars().nth(1);
        if !(matches!(first, '-' | '?' | ':') && next.is_some_and(|c| c != ' ')) {
            return false;
        }
    }
    if text.contains(": ")
        || text.contains(" #")
        || text.ends_with(':')
        || text.starts_with(' ')
        || text.ends_with(' ')
        || text.contains(['\u{feff}', '\u{85}', '\u{2028}', '\u{2029}'])
    {
        return false;
    }
    // SnakeYAML's resolver: these spellings only, case included.
    let resolves = matches!(
        text,
        "yes" | "Yes" | "YES" | "no" | "No" | "NO" | "true" | "True" | "TRUE" | "false" | "False"
            | "FALSE" | "on" | "On" | "ON" | "off" | "Off" | "OFF" | "null" | "Null" | "NULL" | "~"
            | ".nan" | ".NaN" | ".NAN" | ".inf" | ".Inf" | ".INF" | "-.inf" | "-.Inf" | "-.INF"
            | "+.inf" | "+.Inf" | "+.INF"
    ) || text.parse::<f64>().is_ok()
        || text.parse::<i64>().is_ok()
        || (text.starts_with("0x") && i64::from_str_radix(&text[2..], 16).is_ok());
    !resolves
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_bukkit_order_and_writes_like_snakeyaml() {
        let keys = Yaml::parse("y: 1\nyaw: 2.5\n3: x\n").unwrap();
        assert_eq!(keys.keys(false), ["y", "yaw", "3"]);
        let mut doc = Yaml::parse("prefix: \"&d[B&3&lW&f]\"\nmessages:\n  a: \"x\"\nwarps: {}\n").unwrap();
        assert_eq!(doc.get("messages.a"), Some(&Yaml::Str("x".into())));
        doc.set("warps.home.world", Some(Yaml::Str("world".into())));
        doc.set("warps.home.x", Some(Yaml::Float(1.5)));
        doc.set("warps.home.yaw", Some(Yaml::Float(90.0)));
        doc.set("list", Some(Yaml::List(vec![Yaml::Str("a".into()), Yaml::Int(2)])));
        assert_eq!(doc.keys(false), ["prefix", "messages", "warps", "list"]);
        assert_eq!(doc.get("warps").unwrap().keys(true), ["home", "home.world", "home.x", "home.yaw"]);
        assert_eq!(
            doc.dump(),
            "prefix: '&d[B&3&lW&f]'\nmessages:\n  a: x\nwarps:\n  home:\n    world: world\n    x: 1.5\n    yaw: 90.0\nlist:\n- a\n- 2\n"
        );
        doc.set("warps.home", None);
        assert_eq!(doc.get("warps"), Some(&Yaml::Section(Vec::new())));
        assert_eq!(Yaml::parse("").unwrap().dump(), "{}\n");
        assert_eq!(quoted("yes"), "'yes'");
        assert_eq!(quoted("y"), "y");
        assert_eq!(quoted("it's"), "it's");
        assert_eq!(quoted("a: b"), "'a: b'");
        assert_eq!(java_double(1e7), "1.0E7");
        assert_eq!(java_double(-12.25), "-12.25");
    }
}

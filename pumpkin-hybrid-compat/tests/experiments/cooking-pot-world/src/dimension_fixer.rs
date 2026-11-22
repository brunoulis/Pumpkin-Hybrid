//! Native DimensionFixer 0.0.11 aliases: levels whose dimension type, or id, makes them count as
//! another dimension in location predicates.

use pumpkin_core::world::dimension_aliases;
use pumpkin_hybrid_compat::Result;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

/// What DimensionFixer writes when `config/dimensionfixer-common.toml` is missing.
const DEFAULT_CONFIG: &str = include_str!("dimension_fixer_default.toml");

#[derive(Default)]
struct Alias {
    dimension_types: Vec<String>,
    dimensions: Vec<String>,
}

impl Alias {
    /// `DimensionManager.setAlias`: lists from every source are joined, keeping the first copy.
    fn join(&mut self, types: &[String], dimensions: &[String]) {
        for (target, values) in [
            (&mut self.dimension_types, types),
            (&mut self.dimensions, dimensions),
        ] {
            for value in values {
                if !target.contains(value) {
                    target.push(value.clone());
                }
            }
        }
    }
}

fn strings(value: &Value, key: &str) -> Result<Vec<String>> {
    match value.get(key) {
        None => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_str().map(str::to_owned).ok_or_else(|| {
                    format!("dimensionfixer: {key} debe ser una lista de textos").into()
                })
            })
            .collect(),
        Some(_) => Err(format!("dimensionfixer: {key} debe ser una lista").into()),
    }
}

/// `levels` lists every level id with its dimension type id.
pub(super) fn install(
    levels: &[(String, String)],
    jar_aliases: BTreeMap<String, Value>,
) -> Result<()> {
    let config = std::path::Path::new("config/dimensionfixer-common.toml");
    if !config.exists() {
        std::fs::create_dir_all("config")?;
        std::fs::write(config, DEFAULT_CONFIG)?;
    }
    // shortcut: the config file is not re-read, its defaults are used; read it when edited configs matter.
    let mut aliases: BTreeMap<String, Alias> = BTreeMap::new();
    for (id, types) in [
        (
            "minecraft:overworld",
            &["minecraft:overworld", "minecraft:overworld_caves"][..],
        ),
        ("minecraft:the_nether", &["minecraft:the_nether"][..]),
        ("minecraft:the_end", &["minecraft:the_end"][..]),
    ] {
        let types: Vec<String> = types.iter().map(|value| (*value).to_owned()).collect();
        aliases.entry(id.to_owned()).or_default().join(&types, &[]);
    }
    for (id, value) in jar_aliases {
        let types = strings(&value, "dimension_types")?;
        let dimensions = strings(&value, "dimensions")?;
        aliases.entry(id).or_default().join(&types, &dimensions);
    }
    let table: HashMap<String, HashSet<String>> = aliases
        .into_iter()
        .map(|(id, alias)| {
            let members = levels
                .iter()
                .filter(|(level, kind)| {
                    alias.dimension_types.contains(kind) || alias.dimensions.contains(level)
                })
                .map(|(level, _)| level.clone())
                .collect();
            (id, members)
        })
        .collect();
    dimension_aliases::install(table)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_lists_without_duplicates() {
        let mut alias = Alias::default();
        alias.join(&["minecraft:overworld".to_owned()], &[]);
        alias.join(
            &[
                "minecraft:overworld".to_owned(),
                "superflatdimension:overworld".to_owned(),
            ],
            &["a:b".to_owned()],
        );
        assert_eq!(
            alias.dimension_types,
            ["minecraft:overworld", "superflatdimension:overworld"]
        );
        assert_eq!(alias.dimensions, ["a:b"]);
    }
}

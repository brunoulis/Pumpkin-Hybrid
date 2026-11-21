use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use pumpkin_hybrid_compat::{Result, worldgen::visit_predicate_references};
use pumpkin_util::loot_table::{DynamicLootCondition, parser::parse_condition};
use serde_json::Value;

pub(super) fn compile(
    jars: Vec<(PathBuf, BTreeMap<String, Value>)>,
) -> Result<HashMap<String, Arc<DynamicLootCondition>>> {
    let mut definitions = BTreeMap::new();
    for (jar, predicates) in jars {
        for (id, predicate) in predicates {
            if definitions
                .insert(id.clone(), (jar.clone(), predicate))
                .is_some()
            {
                return Err(format!("{}: predicate {id} duplicado", jar.display()).into());
            }
        }
    }
    let references: BTreeMap<_, Vec<_>> = definitions
        .iter()
        .map(|(id, (_, value))| {
            let mut names = Vec::new();
            visit_predicate_references(value, &mut |name| {
                names.push(if name.contains(':') {
                    name.to_owned()
                } else {
                    format!("minecraft:{name}")
                });
            });
            (id.as_str(), names)
        })
        .collect();
    let mut resolved = BTreeMap::new();
    for (name, (jar, _)) in &definitions {
        check_references(name, &references, &mut BTreeSet::new(), &mut resolved)
            .map_err(|error| format!("{}: predicate {name}: {error}", jar.display()))?;
    }
    definitions
        .into_iter()
        .map(|(id, (jar, mut value))| {
            normalize_references(&mut value);
            let condition = parse_condition(&value)
                .ok_or_else(|| format!("{}: predicate {id} inválido", jar.display()))?;
            Ok((id, Arc::new(condition)))
        })
        .collect()
}

fn normalize_references(value: &mut Value) {
    match value {
        Value::String(name) => {
            *value = serde_json::json!({ "type": "minecraft:reference", "name": name })
        }
        Value::Array(terms) => terms.iter_mut().for_each(normalize_references),
        Value::Object(fields) => {
            for key in ["term", "terms"] {
                if let Some(child) = fields.get_mut(key) {
                    normalize_references(child);
                }
            }
        }
        _ => {}
    }
}

fn check_references<'a>(
    name: &'a str,
    references: &'a BTreeMap<&str, Vec<String>>,
    visiting: &mut BTreeSet<&'a str>,
    resolved: &mut BTreeMap<&'a str, usize>,
) -> Result<usize> {
    if let Some(&levels) = resolved.get(name) {
        return Ok(levels);
    }
    let Some(dependencies) = references.get(name) else {
        if pumpkin_data::loot_table::get_loot_predicate(name).is_some() {
            return Ok(1);
        }
        return Err(format!("referencia a predicado desconocido {name}").into());
    };
    if visiting.len() >= 64 || !visiting.insert(name) {
        return Err(format!("ciclo o cadena de predicados demasiado larga en {name}").into());
    }
    let mut levels = 1;
    for dependency in dependencies {
        levels = levels.max(1 + check_references(dependency, references, visiting, resolved)?);
    }
    visiting.remove(name);
    if levels > 64 {
        return Err(format!("cadena de predicados demasiado larga en {name}").into());
    }
    resolved.insert(name, levels);
    Ok(levels)
}

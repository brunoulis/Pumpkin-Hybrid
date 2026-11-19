use super::read_json;
use crate::{Result, jar_reader::JarReader};
use serde::Deserialize;
use serde_json::Value;
use std::path::Path;
use zip::ZipArchive;

const PREFIX: &str = "data/minecraft/worldgen/placed_feature/";

pub struct PlacedFeatureOverride {
    pub name: String,
    pub configured_feature: String,
    pub count: u16,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Definition {
    feature: String,
    placement: [Placement; 1],
}

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
enum Placement {
    #[serde(rename = "minecraft:count")]
    Count { count: u16 },
}

fn vanilla_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

/// Reads the supported data-only Fabric placed feature contract.
/// Other JARs return None so the caller can report its usual inventory error.
pub fn placed_feature_overrides(jar: &Path) -> Result<Option<Vec<PlacedFeatureOverride>>> {
    let mut archive = ZipArchive::new(JarReader::open(jar)?)?;
    if archive.index_for_name("fabric.mod.json").is_none()
        || !archive
            .file_names()
            .any(|name| name.starts_with(PREFIX) && name.ends_with(".json"))
    {
        return Ok(None);
    }
    let metadata: Value = read_json(&mut archive, "fabric.mod.json")?;
    for field in [
        "entrypoints",
        "mixins",
        "jars",
        "languageAdapters",
        "accessWidener",
        "classTweaker",
    ] {
        if metadata.get(field).is_some_and(|value| {
            !value.as_array().is_some_and(Vec::is_empty)
                && !value.as_object().is_some_and(serde_json::Map::is_empty)
        }) {
            return Err(
                format!("fabric.mod.json: {field} requiere ejecutar o transformar Java").into(),
            );
        }
    }
    if metadata["environment"] == "client" {
        return Err("fabric.mod.json: el mod es exclusivo del cliente".into());
    }
    if archive.index_for_name("pack.mcmeta").is_some() {
        let pack: Value = read_json(&mut archive, "pack.mcmeta")?;
        for field in ["overlays", "filter", "features"] {
            if pack.get(field).is_some() {
                return Err(format!("pack.mcmeta: {field} fuera del contrato").into());
            }
        }
    }
    let mut entries = Vec::new();
    for name in archive.file_names().filter(|name| !name.ends_with('/')) {
        if name.ends_with(".class") || name.ends_with(".jar") {
            return Err(format!("{name}: código Java fuera del contrato de generación").into());
        }
        if !name.starts_with("data/") {
            continue;
        }
        let key = name
            .strip_prefix(PREFIX)
            .and_then(|name| name.strip_suffix(".json"))
            .filter(|name| vanilla_name(name))
            .ok_or_else(|| format!("{name}: recurso fuera del contrato de generación"))?;
        entries.push((name.to_owned(), key.to_owned()));
    }
    entries.sort_unstable();
    let overrides = entries
        .into_iter()
        .map(|(entry, name)| {
            let Definition {
                feature,
                placement: [Placement::Count { count }],
            } = read_json(&mut archive, &entry)?;
            let configured_feature = feature.strip_prefix("minecraft:").unwrap_or(&feature);
            if !vanilla_name(configured_feature) || count > 256 {
                return Err(format!("{entry}: referencia o cantidad fuera del contrato").into());
            }
            Ok(PlacedFeatureOverride {
                name,
                configured_feature: configured_feature.to_owned(),
                count,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Some(overrides))
}

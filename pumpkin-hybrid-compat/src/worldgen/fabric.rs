use super::{Definition, FlatDimension, read_json};
use crate::{Result, jar_reader::JarReader};
use serde::Deserialize;
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};
use zip::ZipArchive;

const PREFIX: &str = "data/minecraft/worldgen/placed_feature/";

#[derive(Default)]
pub struct FabricWorldgen {
    pub placed_features: Vec<PlacedFeatureOverride>,
    pub dimensions: Vec<FlatDimension>,
}

pub struct PlacedFeatureOverride {
    pub name: String,
    pub configured_feature: String,
    pub count: u16,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlacedDefinition {
    feature: String,
    placement: [Placement; 1],
}

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
enum Placement {
    #[serde(rename = "minecraft:count")]
    Count { count: u16 },
}

fn identifier_segment(name: &str) -> bool {
    !name.is_empty()
        && name.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
        })
}

fn dimension_entry(name: &str) -> Option<(&str, &str, &str)> {
    let (namespace, rest) = name.strip_prefix("data/")?.split_once('/')?;
    let (kind, path) = rest.split_once('/')?;
    let key = path.strip_suffix(".json")?;
    (matches!(kind, "dimension" | "dimension_type")
        && namespace != "minecraft"
        && identifier_segment(namespace)
        && identifier_segment(key))
    .then_some((namespace, kind, key))
}

/// Reads the supported data-only Fabric world generation contracts.
/// Other JARs return None so the caller can report its usual inventory error.
pub fn fabric_worldgen(jar: &Path) -> Result<Option<FabricWorldgen>> {
    let mut archive = ZipArchive::new(JarReader::open(jar)?)?;
    if archive.index_for_name("fabric.mod.json").is_none()
        || !archive.file_names().any(|name| {
            (name.starts_with(PREFIX) && name.ends_with(".json"))
                || dimension_entry(name).is_some_and(|(_, kind, _)| kind == "dimension")
        })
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
    let mut entries: Vec<_> = archive
        .file_names()
        .filter(|name| !name.ends_with('/'))
        .map(str::to_owned)
        .collect();
    entries.sort_unstable();
    let mut result = FabricWorldgen::default();
    let mut types = BTreeMap::new();
    let mut definitions = Vec::new();
    for name in entries {
        if name.ends_with(".class") || name.ends_with(".jar") {
            return Err(format!("{name}: código Java fuera del contrato de generación").into());
        }
        if !name.starts_with("data/") {
            continue;
        }
        if let Some((namespace, kind, key)) = dimension_entry(&name) {
            let id = format!("{namespace}:{key}");
            if kind == "dimension_type" {
                types.insert(id, name);
            } else {
                definitions.push((id, name));
            }
            continue;
        }
        let key = name
            .strip_prefix(PREFIX)
            .and_then(|name| name.strip_suffix(".json"))
            .filter(|name| identifier_segment(name))
            .ok_or_else(|| format!("{name}: recurso fuera del contrato de generación"))?;
        let PlacedDefinition {
            feature,
            placement: [Placement::Count { count }],
        } = read_json(&mut archive, &name)?;
        let configured_feature = feature.strip_prefix("minecraft:").unwrap_or(&feature);
        if !identifier_segment(configured_feature) || count > 256 {
            return Err(format!("{name}: referencia o cantidad fuera del contrato").into());
        }
        result.placed_features.push(PlacedFeatureOverride {
            name: key.to_owned(),
            configured_feature: configured_feature.to_owned(),
            count,
        });
    }
    for (name, entry) in definitions {
        let definition: Definition = read_json(&mut archive, &entry)?;
        validate_flat_generator(&definition.generator)
            .map_err(|error| format!("{entry}: {error}"))?;
        let type_path = types.remove(&definition.type_name).ok_or_else(|| {
            format!(
                "{entry}: se requiere un tipo de dimensión propio y exclusivo en el mismo JAR ({})",
                definition.type_name
            )
        })?;
        let properties: Value = read_json(&mut archive, &type_path)?;
        validate_dimension_properties(&properties)
            .map_err(|error| format!("{type_path}: {error}"))?;
        let properties =
            serde_json::from_value(properties).map_err(|error| format!("{type_path}: {error}"))?;
        result.dimensions.push(FlatDimension {
            name,
            type_name: definition.type_name,
            generator: definition.generator,
            properties,
        });
    }
    if let Some(path) = types.into_values().next() {
        return Err(format!("{path}: tipo de dimensión sin referencia").into());
    }
    Ok(Some(result))
}

fn validate_flat_generator(generator: &Value) -> Result<()> {
    let object = generator.as_object().ok_or("generador inválido")?;
    if generator["type"] != "minecraft:flat" || object.len() != 2 {
        return Err("se requiere minecraft:flat con ajustes propios".into());
    }
    let settings = generator["settings"]
        .as_object()
        .ok_or("faltan los ajustes planos")?;
    for (key, value) in settings {
        let supported = match key.as_str() {
            "biome" => value
                .as_str()
                .is_some_and(|s| identifier_segment(s.strip_prefix("minecraft:").unwrap_or(s))),
            "layers" => value.as_array().is_some_and(|layers| {
                layers.iter().all(|layer| {
                    layer.as_object().is_some_and(|layer| {
                        layer.len() == 2
                            && layer.get("block").is_some_and(Value::is_string)
                            && layer
                                .get("height")
                                .and_then(Value::as_u64)
                                .is_some_and(|h| h > 0)
                    })
                })
            }),
            "features" | "lakes" => value == false,
            "structure_overrides" => value.as_array().is_some_and(Vec::is_empty),
            _ => false,
        };
        if !supported {
            return Err(format!("ajuste plano {key} fuera del contrato").into());
        }
    }
    if !settings
        .get("structure_overrides")
        .is_some_and(Value::is_array)
        || !settings.contains_key("layers")
        || !settings.contains_key("biome")
    {
        return Err("se requieren layers, biome y structure_overrides vacío".into());
    }
    Ok(())
}

fn validate_dimension_properties(properties: &Value) -> Result<()> {
    let fields = properties.as_object().ok_or("tipo de dimensión inválido")?;
    for key in fields.keys() {
        if !matches!(
            key.as_str(),
            "min_y"
                | "height"
                | "logical_height"
                | "coordinate_scale"
                | "has_skylight"
                | "has_ceiling"
                | "has_ender_dragon_fight"
                | "ambient_light"
                | "infiniburn"
                | "monster_spawn_light_level"
                | "monster_spawn_block_light_limit"
        ) {
            return Err(format!("propiedad de dimensión {key} fuera del contrato").into());
        }
    }
    Ok(())
}

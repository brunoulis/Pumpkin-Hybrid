//! Native Modified Biome Source 0.0.4: a vanilla multi-noise preset narrowed to the biomes a tag
//! allows, with a fallback biome at the centre of the climate space.

use pumpkin_data::tag::{RegistryKey, get_tag_values};
use pumpkin_hybrid_compat::Result;
use serde_json::{Value, json};

/// Vanilla `OverworldBiomeBuilder.addBiomes`, in its order, from the 26.3 server.
const OVERWORLD: &str = include_str!("overworld_biome_parameters.json");
const TYPE: &str = "modifiedbiomesource:minecraft_multi_noise";

fn qualified(id: &str) -> String {
    if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    }
}

/// A biome holder set: a `#tag`, an id or a list of ids.
fn holder_set(value: &Value) -> Result<Vec<String>> {
    match value {
        Value::String(text) => match text.strip_prefix('#') {
            Some(tag) => {
                let names = get_tag_values(RegistryKey::WorldgenBiome, &qualified(tag))
                    .ok_or_else(|| format!("{TYPE}: etiqueta de bioma {text} desconocida"))?;
                Ok(names.iter().map(|name| qualified(name)).collect())
            }
            None => Ok(vec![qualified(text)]),
        },
        Value::Array(items) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(qualified)
                    .ok_or_else(|| format!("{TYPE}: se esperaba un ID de bioma").into())
            })
            .collect(),
        _ => Err(format!("{TYPE}: conjunto de biomas inválido").into()),
    }
}

/// Rewrites the mod's biome source as the vanilla `minecraft:multi_noise` list it builds.
pub(super) fn rewrite(generator: &mut Value) -> Result<()> {
    let Some(source) = generator.get_mut("biome_source") else {
        return Ok(());
    };
    if source["type"] != TYPE {
        return Ok(());
    }
    let mut entries: Vec<Value> = match (source.get("biomes"), source["preset"].as_str()) {
        (Some(Value::Array(biomes)), _) => biomes.clone(),
        (None, Some("minecraft:overworld" | "overworld")) => serde_json::from_str(OVERWORLD)?,
        // shortcut: only the Overworld preset is embedded; add the Nether list when a mod needs it.
        _ => return Err(format!("{TYPE}: preset o biomes fuera del contrato").into()),
    };
    let allows = source.get("allows").map(holder_set).transpose()?;
    let denies = source
        .get("denies")
        .filter(|value| !value.is_null())
        .map(holder_set)
        .transpose()?;
    entries.retain(|entry| {
        let biome = entry["biome"].as_str().map(qualified).unwrap_or_default();
        allows
            .as_ref()
            .is_none_or(|allowed| allowed.contains(&biome))
            && !denies
                .as_ref()
                .is_some_and(|denied| denied.contains(&biome))
    });
    if let Some(fallback) = source.get("fallback").and_then(Value::as_str) {
        entries.push(json!({
            "biome": qualified(fallback),
            "parameters": {
                "temperature": 0.0, "humidity": 0.0, "continentalness": 0.0,
                "erosion": 0.0, "depth": 0.0, "weirdness": 0.0, "offset": 0.0
            }
        }));
    }
    // shortcut: `mod_support` adds Overworld biomes from biome mods; none are supported yet.
    *source = json!({"type": "minecraft:multi_noise", "biomes": entries});
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_allowed_preset_entries_and_adds_the_fallback() {
        let mut generator = json!({"biome_source": {
            "type": TYPE, "preset": "minecraft:overworld", "mod_support": true,
            "allows": "#minecraft:is_badlands", "denies": null, "fallback": "minecraft:badlands"
        }});
        rewrite(&mut generator).unwrap();
        let biomes = generator["biome_source"]["biomes"].as_array().unwrap();
        let preset: Vec<Value> = serde_json::from_str(OVERWORLD).unwrap();
        let kept = preset
            .iter()
            .filter(|entry| {
                matches!(
                    entry["biome"].as_str(),
                    Some(
                        "minecraft:badlands"
                            | "minecraft:eroded_badlands"
                            | "minecraft:wooded_badlands"
                    )
                )
            })
            .count();
        assert_eq!(biomes.len(), kept + 1);
        assert_eq!(biomes.last().unwrap()["biome"], "minecraft:badlands");
        assert_eq!(generator["biome_source"]["type"], "minecraft:multi_noise");
    }
}

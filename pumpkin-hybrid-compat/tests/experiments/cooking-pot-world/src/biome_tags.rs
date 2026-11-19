use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use pumpkin_data::{
    biome::Biome,
    tag::{RegistryKey, get_tag_ids},
};
use pumpkin_hybrid_compat::{
    Result,
    worldgen::{BiomeTag, TagEntry},
};

type Definitions<'a> = BTreeMap<&'a str, Vec<(&'a PathBuf, &'a TagEntry)>>;

fn resolve<'a>(
    name: &'a str,
    definitions: &Definitions<'a>,
    visiting: &mut Vec<&'a str>,
    resolved: &mut BTreeMap<String, Vec<u16>>,
) -> Result<()> {
    if resolved.contains_key(name) {
        return Ok(());
    }
    if visiting.contains(&name) || visiting.len() == 64 {
        return Err(format!("etiqueta #{name}: ciclo o demasiadas referencias anidadas").into());
    }
    visiting.push(name);
    let vanilla = |id: &str| get_tag_ids(RegistryKey::WorldgenBiome, id);
    let mut ids: BTreeSet<u16> = vanilla(name).into_iter().flatten().copied().collect();
    for (jar, entry) in &definitions[name] {
        let (id, required) = entry.parts();
        let found = if let Some(reference) = id.strip_prefix('#') {
            let qualified;
            let reference = if reference.contains(':') {
                reference
            } else {
                qualified = format!("minecraft:{reference}");
                &qualified
            };
            if let Some((&target, _)) = definitions.get_key_value(reference) {
                resolve(target, definitions, visiting, resolved)?;
                ids.extend(resolved[target].iter().copied());
                true
            } else if let Some(existing) = vanilla(reference) {
                ids.extend(existing.iter().copied());
                true
            } else {
                false
            }
        } else {
            let biome = Biome::from_name(id.strip_prefix("minecraft:").unwrap_or(id));
            ids.extend(biome.map(|biome| u16::from(biome.id)));
            biome.is_some()
        };
        if !found && required {
            return Err(format!("{}: etiqueta #{name} requiere {id}", jar.display()).into());
        }
    }
    visiting.pop();
    resolved.insert(name.to_owned(), ids.into_iter().collect());
    Ok(())
}

pub(super) fn install(jars: Vec<(PathBuf, Vec<BiomeTag>)>) -> Result<()> {
    let mut definitions: Definitions<'_> = BTreeMap::new();
    for (jar, tags) in &jars {
        for tag in tags {
            definitions
                .entry(&tag.name)
                .or_default()
                .extend(tag.values.iter().map(|entry| (jar, entry)));
        }
    }
    if definitions.is_empty() {
        return Ok(());
    }
    let mut resolved = BTreeMap::new();
    let mut visiting = Vec::new();
    for &name in definitions.keys() {
        resolve(name, &definitions, &mut visiting, &mut resolved)?;
    }
    let count = resolved.len();
    pumpkin_data::biome_tags::install(resolved)?;
    println!("Generación Fabric: {count} etiquetas de biomas");
    Ok(())
}

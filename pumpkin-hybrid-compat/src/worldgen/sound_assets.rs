use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

use serde_json::Value;
use zip::ZipArchive;

use super::{read_resource_with_limit, tags::valid_resource_id};
use crate::{Result, jar_reader::JarReader};

const BANK_LIMIT: u64 = 2 * 1024 * 1024;
const CLIP_LIMIT: u64 = 32 * 1024 * 1024;

type Bank = BTreeMap<String, Value>;

struct SoundAssets {
    jars: Vec<(PathBuf, ZipArchive<JarReader>)>,
    banks: BTreeMap<String, Vec<(PathBuf, Bank)>>,
    events: BTreeMap<String, Bank>,
    clips: BTreeMap<String, Vec<u8>>,
}

fn resource_location(id: &str) -> Result<(&str, &str)> {
    if !valid_resource_id(id) {
        return Err(format!("identificador de sonido inválido {id:?}").into());
    }
    Ok(id.split_once(':').unwrap_or(("minecraft", id)))
}

impl SoundAssets {
    fn event(&mut self, namespace: &str, key: &str) -> Result<Value> {
        if !self.banks.contains_key(namespace) {
            let path = format!("assets/{namespace}/sounds.json");
            let mut banks = Vec::new();
            for (jar, archive) in &mut self.jars {
                if archive.index_for_name(&path).is_some() {
                    let bytes = read_resource_with_limit(archive, &path, BANK_LIMIT)?;
                    let bank = serde_json::from_slice(&bytes)
                        .map_err(|error| format!("{}: {path}: {error}", jar.display()))?;
                    banks.push((jar.clone(), bank));
                }
            }
            self.banks.insert(namespace.to_owned(), banks);
        }
        let mut definitions = self.banks[namespace]
            .iter()
            .filter_map(|(jar, bank)| bank.get(key).map(|event| (jar, event)));
        let (first_jar, event) = definitions
            .next()
            .ok_or_else(|| format!("evento de sonido {namespace}:{key} ausente en sounds.json"))?;
        if let Some((jar, _)) = definitions.find(|(_, other)| *other != event) {
            return Err(format!(
                "evento de sonido {namespace}:{key} en conflicto entre {} y {}",
                first_jar.display(),
                jar.display()
            )
            .into());
        }
        Ok(event.clone())
    }

    fn clip(&mut self, namespace: &str, name: &str) -> Result<()> {
        let path = format!("assets/{namespace}/sounds/{name}.ogg");
        if self.clips.contains_key(&path) {
            return Ok(());
        }
        let mut resolved = None;
        for (jar, archive) in &mut self.jars {
            if archive.index_for_name(&path).is_some() {
                let bytes = read_resource_with_limit(archive, &path, CLIP_LIMIT)?;
                if let Some((first_jar, first)) = &resolved {
                    if &bytes != first {
                        return Err(format!(
                            "{path} en conflicto entre {first_jar} y {}",
                            jar.display()
                        )
                        .into());
                    }
                } else {
                    resolved = Some((jar.display().to_string(), bytes));
                }
            }
        }
        let (_, bytes) = resolved.ok_or_else(|| format!("sonido {path} ausente en los JAR"))?;
        self.clips.insert(path, bytes);
        Ok(())
    }

    fn include_event(&mut self, id: &str, visiting: &mut Vec<String>) -> Result<()> {
        let (namespace, key) = resource_location(id)?;
        if self
            .events
            .get(namespace)
            .is_some_and(|bank| bank.contains_key(key))
        {
            return Ok(());
        }
        let qualified = format!("{namespace}:{key}");
        if visiting.len() == 64 || visiting.contains(&qualified) {
            return Err(
                format!("evento de sonido {qualified}: ciclo o demasiadas referencias").into(),
            );
        }
        visiting.push(qualified.clone());
        let event = self.event(namespace, key)?;
        for entry in event["sounds"]
            .as_array()
            .ok_or_else(|| format!("evento de sonido {qualified}: falta sounds"))?
        {
            let name = entry
                .as_str()
                .or_else(|| entry["name"].as_str())
                .ok_or_else(|| format!("evento de sonido {qualified}: falta name"))?;
            let (target_namespace, target) = resource_location(name)?;
            let kind = entry.get("type").map_or(Some("file"), Value::as_str);
            match kind {
                Some("file") if target_namespace != "minecraft" => {
                    self.clip(target_namespace, target)?
                }
                Some("event") if target_namespace != "minecraft" => {
                    self.include_event(name, visiting)?
                }
                Some("file" | "event") => {}
                _ => return Err(format!("evento de sonido {qualified}: type inválido").into()),
            }
        }
        visiting.pop();
        self.events
            .entry(namespace.to_owned())
            .or_default()
            .insert(key.to_owned(), event);
        Ok(())
    }
}

pub(super) fn load(
    events: &BTreeSet<String>,
    jars: &[PathBuf],
) -> Result<BTreeMap<String, Vec<u8>>> {
    let mut assets = SoundAssets {
        jars: jars
            .iter()
            .map(|path| Ok((path.clone(), ZipArchive::new(JarReader::open(path)?)?)))
            .collect::<Result<_>>()?,
        banks: BTreeMap::new(),
        events: BTreeMap::new(),
        clips: BTreeMap::new(),
    };
    for id in events {
        assets.include_event(id, &mut Vec::new())?;
    }
    for (namespace, events) in assets.events {
        assets.clips.insert(
            format!("assets/{namespace}/sounds.json"),
            serde_json::to_vec(&events)?,
        );
    }
    Ok(assets.clips)
}

#[cfg(test)]
mod tests {
    use std::{fs::File, io::Write};

    use super::*;

    #[test]
    fn resolves_sound_event_aliases_and_clips_across_jars() {
        let dir = tempfile::tempdir().unwrap();
        let jars = [
            (
                dir.path().join("event.jar"),
                [
                    (
                        "assets/example/sounds.json",
                        r#"{"chime":{"sounds":[{"name":"other:note","type":"event"}]}}"#,
                    ),
                    ("assets/example/unused.ogg", "unreferenced"),
                ],
            ),
            (
                dir.path().join("clip.jar"),
                [
                    (
                        "assets/other/sounds.json",
                        r#"{"note":{"sounds":["other:effects/chime"]}}"#,
                    ),
                    ("assets/other/sounds/effects/chime.ogg", "clip bytes"),
                ],
            ),
        ];
        for (path, entries) in &jars {
            let mut archive = zip::ZipWriter::new(File::create(path).unwrap());
            for (name, contents) in entries {
                archive
                    .start_file(*name, zip::write::SimpleFileOptions::default())
                    .unwrap();
                archive.write_all(contents.as_bytes()).unwrap();
            }
            archive.finish().unwrap();
        }
        let [event, clip] = jars.map(|(path, _)| path);
        let events = BTreeSet::from(["example:chime".to_owned()]);
        let assets = load(&events, &[event.clone(), clip]).unwrap();
        assert_eq!(
            assets.keys().map(String::as_str).collect::<Vec<_>>(),
            [
                "assets/example/sounds.json",
                "assets/other/sounds.json",
                "assets/other/sounds/effects/chime.ogg"
            ]
        );
        assert_eq!(
            assets["assets/other/sounds/effects/chime.ogg"],
            b"clip bytes"
        );
        assert_eq!(
            load(&events, &[event]).unwrap_err().to_string(),
            "evento de sonido other:note ausente en sounds.json"
        );
    }
}

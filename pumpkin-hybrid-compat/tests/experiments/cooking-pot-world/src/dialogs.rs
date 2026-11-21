use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

use pumpkin_core::data::datapack::dynamic_registry_loader::json_to_registry_nbt_bytes;
use pumpkin_data::registry::{REGISTRY_V_26_3, RegistryEntryData};
use pumpkin_data::tag::{RegistryKey, get_tag_ids};
use pumpkin_hybrid_compat::{Result, worldgen::FabricDialog};

fn qualified(id: &str) -> String {
    if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    }
}

/// Checks that every dialog reference resolves and returns the entries of the dialog registry.
pub(super) fn compile(
    jars: Vec<(PathBuf, BTreeMap<String, FabricDialog>)>,
) -> Result<HashMap<String, RegistryEntryData>> {
    let mut dialogs: BTreeMap<String, (PathBuf, FabricDialog)> = BTreeMap::new();
    for (jar, definitions) in jars {
        for (id, dialog) in definitions {
            if let Some((previous, _)) = dialogs.get(&id) {
                return Err(format!(
                    "{}: dialog {id} ya se declara en {}",
                    jar.display(),
                    previous.display()
                )
                .into());
            }
            dialogs.insert(id, (jar.clone(), dialog));
        }
    }
    let vanilla: BTreeSet<String> = REGISTRY_V_26_3
        .iter()
        .filter(|registry| registry.registry_id == "dialog")
        .flat_map(|registry| registry.entries)
        .map(|entry| format!("minecraft:{}", entry.name))
        .collect();
    for (id, (jar, dialog)) in &dialogs {
        for target in &dialog.references {
            let found = match target.strip_prefix('#') {
                Some(tag) => get_tag_ids(RegistryKey::Dialog, &qualified(tag)).is_some(),
                None => {
                    let target = qualified(target);
                    dialogs.contains_key(&target) || vanilla.contains(&target)
                }
            };
            if !found {
                return Err(
                    format!("{}: dialog {id} hace referencia a {target}", jar.display()).into(),
                );
            }
        }
    }
    if !dialogs.is_empty() {
        println!("Diálogos Fabric: {}", dialogs.len());
    }
    Ok(dialogs
        .into_iter()
        .map(|(id, (_, dialog))| {
            let entry = RegistryEntryData {
                entry_id: id.clone(),
                data: Some(json_to_registry_nbt_bytes(&dialog.definition)),
            };
            (id, entry)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dialog(json: &str, references: &[&str]) -> FabricDialog {
        FabricDialog {
            definition: serde_json::from_str(json).unwrap(),
            references: references.iter().map(|id| (*id).to_owned()).collect(),
        }
    }

    #[test]
    fn resolves_references_to_jar_and_vanilla_dialogs() {
        let menu = r#"{"type":"multi_action","title":"m","actions":[
            {"label":"a","action":{"type":"show_dialog","dialog":"other:page"}},
            {"label":"b","action":{"type":"show_dialog","dialog":"server_links"}}]}"#;
        let list = r##"{"type":"dialog_list","title":"l","dialogs":"#minecraft:quick_actions"}"##;
        let entries = compile(vec![
            (
                PathBuf::from("a.jar"),
                BTreeMap::from([(
                    "example:menu".to_owned(),
                    dialog(menu, &["other:page", "server_links"]),
                )]),
            ),
            (
                PathBuf::from("b.jar"),
                BTreeMap::from([(
                    "other:page".to_owned(),
                    dialog(list, &["#minecraft:quick_actions"]),
                )]),
            ),
        ])
        .unwrap();
        assert_eq!(entries.len(), 2);
        assert!(entries["example:menu"].data.is_some());

        let error = compile(vec![(
            PathBuf::from("a.jar"),
            BTreeMap::from([(
                "example:menu".to_owned(),
                dialog(menu, &["other:page", "server_links"]),
            )]),
        )])
        .unwrap_err()
        .to_string();
        assert!(
            error.contains("a.jar") && error.contains("other:page"),
            "{error}"
        );
    }
}

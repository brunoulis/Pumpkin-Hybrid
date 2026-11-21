use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use pumpkin_core::data::datapack::damage_type_loader::DamageTypeDefinition;
use pumpkin_data::registry::REGISTRY_V_26_3;
use pumpkin_hybrid_compat::{
    Result,
    worldgen::{FabricDamageType, TagDefinition},
};

/// Damage types and damage type tags declared by the installed JARs.
#[derive(Default)]
pub(super) struct DamageResources {
    types: BTreeMap<String, (PathBuf, FabricDamageType)>,
    tags: Vec<(PathBuf, Vec<TagDefinition>)>,
}

/// Definitions for the builtin datapack and the tag additions with member names.
pub(super) type CompiledDamage = (
    HashMap<String, DamageTypeDefinition>,
    BTreeMap<String, Vec<String>>,
);

impl DamageResources {
    pub(super) fn add(
        &mut self,
        jar: &Path,
        types: BTreeMap<String, FabricDamageType>,
        tags: Vec<TagDefinition>,
    ) -> Result<()> {
        for (id, damage) in types {
            if let Some((previous, _)) = self.types.get(&id) {
                return Err(format!(
                    "{}: damage_type {id} ya se declara en {}",
                    jar.display(),
                    previous.display()
                )
                .into());
            }
            self.types.insert(id, (jar.to_owned(), damage));
        }
        if !tags.is_empty() {
            self.tags.push((jar.to_owned(), tags));
        }
        Ok(())
    }

    pub(super) fn compile(self) -> Result<CompiledDamage> {
        // The vanilla entries keep their registry order, so a generated tag id is a position.
        let names: Vec<String> = REGISTRY_V_26_3
            .iter()
            .filter(|registry| registry.registry_id == "damage_type")
            .flat_map(|registry| registry.entries)
            .map(|entry| format!("minecraft:{}", entry.name))
            .chain(self.types.keys().cloned())
            .collect();
        let tags = super::registry_tags::resolve_damage_types(&self.tags, &names)?;
        let types = self
            .types
            .into_iter()
            .map(|(id, (jar, damage))| {
                let definition = serde_json::to_value(&damage)
                    .and_then(serde_json::from_value)
                    .map_err(|error| format!("{}: damage_type {id}: {error}", jar.display()))?;
                Ok((id, definition))
            })
            .collect::<Result<HashMap<_, _>>>()?;
        if !types.is_empty() || !tags.is_empty() {
            println!(
                "Daño Fabric: {} tipos, {} etiquetas",
                types.len(),
                tags.len()
            );
        }
        Ok((types, tags))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(name: &str, document: &str) -> TagDefinition {
        let mut definition: TagDefinition = serde_json::from_str(document).unwrap();
        definition.name = name.to_owned();
        definition
    }

    fn sanity() -> FabricDamageType {
        serde_json::from_str(
            r#"{"message_id":"backrooms.sanity","exhaustion":0,"scaling":"never",
                "effects":"poking","death_message_type":"default"}"#,
        )
        .unwrap()
    }

    #[test]
    fn compiles_original_definitions_and_resolves_tags_against_the_registry() {
        let mut resources = DamageResources::default();
        resources
            .add(
                Path::new("aria.jar"),
                BTreeMap::from([("backrooms:sanity".to_owned(), sanity())]),
                vec![tag(
                    "minecraft:no_knockback",
                    r#"{"values":["backrooms:sanity"]}"#,
                )],
            )
            .unwrap();
        resources
            .add(
                Path::new("extra.jar"),
                BTreeMap::new(),
                vec![tag(
                    "example:quiet",
                    r##"{"values":["#minecraft:no_knockback",
                        {"id":"example:absent","required":false}]}"##,
                )],
            )
            .unwrap();
        let (types, tags) = resources.compile().unwrap();
        let definition = &types["backrooms:sanity"];
        assert_eq!(definition.message_id, "backrooms.sanity");
        assert_eq!(definition.exhaustion, 0.0);
        assert!(tags["minecraft:no_knockback"].contains(&"backrooms:sanity".to_owned()));
        assert!(tags["minecraft:no_knockback"].contains(&"minecraft:explosion".to_owned()));
        assert!(tags["example:quiet"].contains(&"backrooms:sanity".to_owned()));
        assert!(
            !tags["example:quiet"]
                .iter()
                .any(|name| name == "example:absent")
        );
    }

    #[test]
    fn rejects_duplicates_and_missing_required_members() {
        let mut resources = DamageResources::default();
        let types = || BTreeMap::from([("backrooms:sanity".to_owned(), sanity())]);
        resources
            .add(Path::new("a.jar"), types(), Vec::new())
            .unwrap();
        let error = resources
            .add(Path::new("b.jar"), types(), Vec::new())
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("b.jar") && error.contains("a.jar"),
            "{error}"
        );

        let mut resources = DamageResources::default();
        resources
            .add(
                Path::new("bad.jar"),
                BTreeMap::new(),
                vec![tag(
                    "minecraft:no_knockback",
                    r#"{"values":["backrooms:window"]}"#,
                )],
            )
            .unwrap();
        let error = resources.compile().unwrap_err().to_string();
        assert!(
            error.contains("bad.jar") && error.contains("backrooms:window"),
            "{error}"
        );
    }
}

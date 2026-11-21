//! Validates item declarations without decoding their runtime components.

use super::tags::valid_resource_id;
use crate::Result;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilamentItem {
    pub id: String,
    pub vanilla_item: Option<String>,
    pub item_resource: Option<ItemResource>,
    pub item_model: Option<String>,
    pub display_name: Option<Value>,
    pub group: Option<String>,
    #[serde(default)]
    pub translations: BTreeMap<String, String>,
    #[serde(default)]
    pub item_tags: Vec<String>,
    #[serde(default)]
    pub components: BTreeMap<String, Value>,
    #[serde(default)]
    pub behaviour: BTreeMap<String, Value>,
    #[serde(default)]
    pub properties: ItemProperties,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ItemResource {
    pub models: BTreeMap<String, String>,
    pub parent: Option<String>,
    pub textures: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ItemProperties {
    pub stack_size: u8,
    pub durability: Option<i32>,
    pub lore: Vec<Value>,
    pub fire_resistant: bool,
    pub copy_components: bool,
    pub copy_tags: bool,
}

impl Default for ItemProperties {
    fn default() -> Self {
        Self {
            stack_size: 64,
            durability: None,
            lore: Vec::new(),
            fire_resistant: false,
            copy_components: false,
            copy_tags: false,
        }
    }
}

impl FilamentItem {
    pub(super) fn parse(bytes: &[u8]) -> Result<Self> {
        let item: Self = serde_json::from_slice(bytes)?;
        if !item.id.contains(':')
            || item.id.starts_with("minecraft:")
            || !valid_resource_id(&item.id)
        {
            return Err(format!("ID de ítem de Filament inválido {:?}", item.id).into());
        }
        if !(1..=99).contains(&item.properties.stack_size)
            || item.properties.durability.is_some_and(|value| value <= 0)
        {
            return Err(format!("{}: tamaño de pila o durabilidad fuera de rango", item.id).into());
        }
        let resource = item.item_resource.iter();
        let references = item
            .vanilla_item
            .iter()
            .chain(&item.item_model)
            .chain(&item.group)
            .chain(&item.item_tags)
            .chain(item.components.keys())
            .chain(item.behaviour.keys())
            .chain(
                resource
                    .clone()
                    .flat_map(|resource| resource.models.values()),
            )
            .chain(resource.clone().flat_map(|resource| resource.parent.iter()))
            .chain(
                resource.flat_map(|resource| resource.textures.values().flat_map(BTreeMap::values)),
            );
        for id in references {
            if !valid_resource_id(id) {
                return Err(format!("{}: referencia de ítem inválida {id:?}", item.id).into());
            }
        }
        Ok(item)
    }
}

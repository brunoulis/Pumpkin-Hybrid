use std::{collections::BTreeMap, path::PathBuf};

use pumpkin_data::{
    Advancement,
    advancement_data::{
        AdvancementCondition, AdvancementCriterion, AdvancementDisplay, AdvancementReward,
        FrameType, InventoryChangedCondition, ItemCondition, LocationCondition,
        install_advancements,
    },
    item::Item,
    item_stack::ItemStack,
    structures::StructureKeys,
    tag::{RegistryKey, get_tag_values},
};
use pumpkin_hybrid_compat::{
    Result,
    worldgen::{
        AdvancementCriterion as FabricCriterion, AdvancementFrame, AdvancementPlayerCondition,
        FabricAdvancement,
    },
};
use pumpkin_util::identifier::Identifier;

pub(super) fn install(jars: Vec<(PathBuf, BTreeMap<String, FabricAdvancement>)>) -> Result<()> {
    let mut additions = BTreeMap::new();
    for (jar, definitions) in jars {
        for (name, definition) in definitions {
            let id = Identifier::parse(&name)?;
            let advancement = lower(id.clone(), definition)
                .map_err(|error| format!("{}: advancement {name}: {error}", jar.display()))?;
            if additions.insert(id, advancement).is_some() {
                return Err(format!("{}: advancement {name} duplicado", jar.display()).into());
            }
        }
    }
    let count = additions.len();
    install_advancements(additions)?;
    if count > 0 {
        println!("Avances Fabric: {count}");
    }
    Ok(())
}

fn lower(id: Identifier, definition: FabricAdvancement) -> Result<Advancement> {
    let parent = definition
        .parent
        .as_deref()
        .map(Identifier::parse)
        .transpose()?;
    let display = definition
        .display
        .map(|display| -> Result<&'static AdvancementDisplay> {
            let item = Item::from_registry_key(&display.icon.id)
                .ok_or_else(|| format!("display.icon.id desconocido {}", display.icon.id))?;
            Ok(Box::leak(Box::new(
                AdvancementDisplay::new(
                    "",
                    "",
                    ItemStack::new(1, item),
                    match display.frame {
                        AdvancementFrame::Task => FrameType::Task,
                        AdvancementFrame::Goal => FrameType::Goal,
                        AdvancementFrame::Challenge => FrameType::Challenge,
                    },
                    display.background.map(|background| &*background.leak()),
                    display.show_toast,
                    display.hidden,
                    display.announce_to_chat,
                    0.0,
                    0.0,
                )
                .with_text_components(display.title, display.description),
            )))
        })
        .transpose()?;
    let mut criteria = Vec::with_capacity(definition.criteria.len());
    for (name, criterion) in definition.criteria {
        let (trigger, conditions) = match criterion {
            FabricCriterion::Impossible {} => ("minecraft:impossible", AdvancementCondition::Empty),
            FabricCriterion::Tick {} => ("minecraft:tick", AdvancementCondition::Tick),
            FabricCriterion::InventoryChanged { conditions } => {
                let items: Vec<_> = conditions
                    .items
                    .into_iter()
                    .map(|item| {
                        let tag: Option<&'static str> =
                            item.item_tag().map(|tag| &*tag.to_owned().leak());
                        let keys = if tag.is_some() {
                            &[] as &[_]
                        } else {
                            &*item
                                .items
                                .into_iter()
                                .flat_map(|ids| ids.into_names())
                                .map(|id| &*id.leak())
                                .collect::<Vec<_>>()
                                .leak()
                        };
                        let (min, max) = item
                            .count
                            .as_ref()
                            .map_or((None, None), |count| count.bounds());
                        ItemCondition {
                            items: keys,
                            tag,
                            count_min: min.map(i64::from),
                            count_max: max.map(i64::from),
                            ..ItemCondition::default()
                        }
                    })
                    .collect();
                (
                    "minecraft:inventory_changed",
                    AdvancementCondition::InventoryChanged(Box::leak(Box::new(
                        InventoryChangedCondition {
                            items: items.leak(),
                            slots: None,
                        },
                    ))),
                )
            }
            FabricCriterion::RecipeUnlocked { conditions } => {
                let recipes: Vec<&'static str> = conditions
                    .recipes
                    .into_names()
                    .into_iter()
                    .map(|id| &*id.leak())
                    .collect();
                (
                    "minecraft:recipe_unlocked",
                    AdvancementCondition::RecipeUnlockedAny(recipes.leak()),
                )
            }
            FabricCriterion::Location { conditions } => {
                let AdvancementPlayerCondition::LocationCheck { predicate, .. } = conditions.player;
                if let Some(biome) = &predicate.biomes {
                    let known = if let Some(tag) = biome.strip_prefix('#') {
                        get_tag_values(RegistryKey::WorldgenBiome, tag).is_some()
                    } else {
                        pumpkin_data::biome_registry::by_name(biome).is_some()
                    };
                    if !known {
                        return Err(format!(
                            "criteria.{name}: bioma o etiqueta desconocido {biome}"
                        )
                        .into());
                    }
                }
                if let Some(structure) = &predicate.structures {
                    let known = if let Some(tag) = structure.strip_prefix('#') {
                        get_tag_values(RegistryKey::WorldgenStructure, tag).is_some()
                            || get_tag_values(
                                RegistryKey::WorldgenStructure,
                                &format!("minecraft:{tag}"),
                            )
                            .is_some()
                    } else {
                        StructureKeys::from_name(structure).is_some()
                    };
                    if !known {
                        return Err(format!(
                            "criteria.{name}: estructura o etiqueta desconocida {structure}"
                        )
                        .into());
                    }
                }
                let location = Box::leak(Box::new(LocationCondition {
                    biome: predicate.biomes.map(|biome| &*biome.leak()),
                    dimension: predicate.dimension.map(|dimension| &*dimension.leak()),
                    structure: predicate.structures.map(|structure| &*structure.leak()),
                    ..LocationCondition::default()
                }));
                let condition = match predicate.position {
                    Some(position) => AdvancementCondition::LocationWithPosition {
                        location,
                        axes: Box::leak(Box::new(position.bounds())),
                    },
                    None => AdvancementCondition::Location(location),
                };
                ("minecraft:location", condition)
            }
        };
        criteria.push(AdvancementCriterion {
            name: name.leak(),
            trigger,
            conditions,
        });
    }
    let names: Vec<_> = criteria.iter().map(|criterion| criterion.name).collect();
    let requirements: Vec<&'static [&'static str]> = match definition.requirements {
        Some(groups) => groups
            .into_iter()
            .map(|group| {
                &*group
                    .into_iter()
                    .map(|member| {
                        names
                            .iter()
                            .copied()
                            .find(|name| *name == member)
                            .expect("validated criterion")
                    })
                    .collect::<Vec<_>>()
                    .leak()
            })
            .collect(),
        None => names.iter().map(|name| &*vec![*name].leak()).collect(),
    };
    Ok(Advancement {
        id,
        parent,
        display,
        send_telemetry: definition.sends_telemetry_event,
        reward: Box::leak(Box::new(AdvancementReward {
            experience: definition.rewards.experience,
            recipes: definition
                .rewards
                .recipes
                .into_iter()
                .map(|id| &*id.leak())
                .collect::<Vec<_>>()
                .leak(),
        })),
        requirements: requirements.leak(),
        criteria: names.leak(),
        criteria_definitions: criteria.leak(),
    })
}

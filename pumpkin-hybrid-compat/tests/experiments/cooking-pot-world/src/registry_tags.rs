use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use pumpkin_data::{
    Block, BlockId, biome_registry, dynamic_tag,
    entity::EntityType,
    item::Item,
    structure_registry,
    tag::{RegistryKey, get_tag_ids},
};
use pumpkin_hybrid_compat::{Result, worldgen::TagDefinition};

/// Each tag's entries: source, id, required, and whether it is a `fabric:remove` entry.
type Definitions<'a> = BTreeMap<&'a str, Vec<(&'a Path, &'a str, bool, bool)>>;

fn resolve<'a>(
    name: &'a str,
    definitions: &Definitions<'a>,
    registry: RegistryKey,
    member_id: &impl Fn(&str) -> Option<u16>,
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
    let vanilla = |id: &str| get_tag_ids(registry, id);
    let mut ids = Vec::new();
    let mut seen = BTreeSet::new();
    let removing = std::cell::Cell::new(false);
    let mut push = |id| {
        if removing.get() {
            if seen.remove(&id) {
                ids.retain(|&kept| kept != id);
            }
        } else if seen.insert(id) {
            ids.push(id);
        }
    };
    vanilla(name)
        .into_iter()
        .flatten()
        .copied()
        .for_each(&mut push);
    for &(source, id, required, remove) in &definitions[name] {
        removing.set(remove);
        let found = if let Some(reference) = id.strip_prefix('#') {
            let qualified;
            let reference = if reference.contains(':') {
                reference
            } else {
                qualified = format!("minecraft:{reference}");
                &qualified
            };
            if let Some((&target, _)) = definitions.get_key_value(reference) {
                resolve(target, definitions, registry, member_id, visiting, resolved)?;
                resolved[target].iter().copied().for_each(&mut push);
                true
            } else if let Some(existing) = vanilla(reference) {
                existing.iter().copied().for_each(&mut push);
                true
            } else {
                false
            }
        } else {
            let member = member_id(id);
            member.into_iter().for_each(&mut push);
            member.is_some()
        };
        if !found && required && !remove {
            return Err(format!("{}: etiqueta #{name} requiere {id}", source.display()).into());
        }
    }
    visiting.pop();
    resolved.insert(name.to_owned(), ids);
    Ok(())
}

fn definitions(jars: &[(PathBuf, Vec<TagDefinition>)]) -> Definitions<'_> {
    let mut definitions: Definitions<'_> = BTreeMap::new();
    for (jar, tags) in jars {
        for tag in tags {
            definitions
                .entry(&tag.name)
                .or_default()
                .extend(
                    tag.values
                        .iter()
                        .map(|entry| (entry, false))
                        .chain(tag.remove.iter().map(|entry| (entry, true)))
                        .map(|(entry, remove)| {
                            let (id, required) = entry.parts();
                            (jar.as_path(), id, required, remove)
                        }),
                );
        }
    }
    definitions
}

fn resolve_all(
    definitions: &Definitions<'_>,
    registry: RegistryKey,
    member_id: impl Fn(&str) -> Option<u16>,
) -> Result<BTreeMap<String, Vec<u16>>> {
    let mut resolved = BTreeMap::new();
    let mut visiting = Vec::new();
    for &name in definitions.keys() {
        resolve(
            name,
            definitions,
            registry,
            &member_id,
            &mut visiting,
            &mut resolved,
        )?;
    }
    // Vanilla `TagLoader` order: entries as listed, nested tags in place, first repeat kept.
    Ok(resolved)
}

pub(super) fn resolve_timelines(
    jars: &[(PathBuf, Vec<TagDefinition>)],
    names: &[String],
) -> Result<BTreeMap<String, Vec<String>>> {
    resolve_names(&definitions(jars), names, RegistryKey::Timeline)
}

/// Resolves damage type tags to member names. `names` lists the registry in id order.
pub(super) fn resolve_damage_types(
    jars: &[(PathBuf, Vec<TagDefinition>)],
    names: &[String],
) -> Result<BTreeMap<String, Vec<String>>> {
    resolve_names(&definitions(jars), names, RegistryKey::DamageType)
}

fn resolve_names<T: AsRef<str> + Clone>(
    definitions: &Definitions<'_>,
    names: &[T],
    registry: RegistryKey,
) -> Result<BTreeMap<String, Vec<T>>> {
    let resolved = resolve_all(definitions, registry, |id| {
        let id = id.strip_prefix("minecraft:").unwrap_or(id);
        let index = names
            .iter()
            .map(AsRef::as_ref)
            .position(|name| name.strip_prefix("minecraft:").unwrap_or(name) == id)?;
        u16::try_from(index).ok()
    })?;
    resolved
        .into_iter()
        .map(|(tag, values)| {
            let values = values
                .into_iter()
                .map(|id| {
                    names
                        .get(usize::from(id))
                        .cloned()
                        .ok_or("ID de miembro inválido en etiqueta Fabric")
                })
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok((tag, values))
        })
        .collect()
}

pub(super) fn install_biomes(jars: Vec<(PathBuf, Vec<TagDefinition>)>) -> Result<()> {
    let resolved = resolve_all(&definitions(&jars), RegistryKey::WorldgenBiome, |id| {
        biome_registry::by_name(id).map(|biome| u16::from(biome.id))
    })?;
    if !resolved.is_empty() {
        let count = resolved.len();
        pumpkin_data::biome_tags::install(resolved)?;
        println!("Generación Fabric: {count} etiquetas de biomas");
    }
    Ok(())
}

pub(super) fn install_blocks(jars: Vec<(PathBuf, Vec<TagDefinition>)>) -> Result<()> {
    install_tag_overlay(
        &jars,
        RegistryKey::Block,
        dynamic_tag::VANILLA_BLOCK_TAG_REFERENCES,
        |id| Block::from_name(id).map(|block| block.id.as_u16()),
        |id| BlockId::from_raw(id).map(|block| block.to_block().name.to_owned()),
        "bloques",
    )
}

pub(super) fn install_items(jars: Vec<(PathBuf, Vec<TagDefinition>)>) -> Result<()> {
    install_tag_overlay(
        &jars,
        RegistryKey::Item,
        dynamic_tag::VANILLA_ITEM_TAG_REFERENCES,
        |id| Item::from_registry_key(id).map(|item| item.id),
        |id| Item::from_id(id).map(|item| item.resource_location().into_owned()),
        "ítems",
    )
}

pub(super) fn install_entity_types(jars: Vec<(PathBuf, Vec<TagDefinition>)>) -> Result<()> {
    install_tag_overlay(
        &jars,
        RegistryKey::EntityType,
        dynamic_tag::VANILLA_ENTITY_TYPE_TAG_REFERENCES,
        |name| EntityType::from_name(name).map(|entity_type| entity_type.id),
        |id| {
            EntityType::from_raw(id)
                .or_else(|| {
                    EntityType::dynamic_types()
                        .iter()
                        .find(|entity| entity.id == id)
                })
                .map(|entity| entity.persistent_name().into_owned())
        },
        "tipos de entidad",
    )
}

pub(super) fn install_enchantments(jars: Vec<(PathBuf, Vec<TagDefinition>)>) -> Result<()> {
    // shortcut: no table of vanilla enchantment parent tags is generated, so an addition to a
    // nested tag (`non_treasure`) does not reach its parents (`in_enchanting_table`); generate one
    // like the item tag references when a pack relies on it.
    install_tag_overlay(
        &jars,
        RegistryKey::Enchantment,
        &[],
        |name| {
            pumpkin_data::Enchantment::from_name(name).map(|enchantment| u16::from(enchantment.id))
        },
        |id| {
            u8::try_from(id)
                .ok()
                .and_then(pumpkin_data::Enchantment::from_id)
                .map(|enchantment| enchantment.name.to_owned())
        },
        "encantamientos",
    )
}

fn definitions_with_parents<'a>(
    jars: &'a [(PathBuf, Vec<TagDefinition>)],
    references: &[(&'static str, &'static str)],
) -> Definitions<'a> {
    let mut definitions = definitions(jars);
    // Generated tag IDs are already flattened. Revisit each shipped parent of a changed tag.
    loop {
        let mut changed = false;
        for &(parent, reference) in references {
            if definitions.contains_key(&reference[1..]) && !definitions.contains_key(parent) {
                definitions.insert(parent, Vec::new());
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    for &(parent, reference) in references {
        if definitions.contains_key(&reference[1..]) {
            definitions
                .get_mut(parent)
                .expect("tag closure includes the parent")
                .push((Path::new("Minecraft"), reference, true, false));
        }
    }
    definitions
}

pub(super) fn install_structures(jars: Vec<(PathBuf, Vec<TagDefinition>)>) -> Result<()> {
    let definitions = definitions_with_parents(&jars, structure_registry::VANILLA_TAG_REFERENCES);
    if definitions.is_empty() {
        return Ok(());
    }
    // Pumpkin's generated vanilla tag IDs index the alphabetically ordered vanilla names.
    let names: Vec<_> = structure_registry::names().collect();
    let tags = resolve_names(&definitions, &names, RegistryKey::WorldgenStructure)?;
    if let Some(members) = tags.get("repurposed_structures:larger_locate_search") {
        super::repurposed::widen_locate(members.iter().map(|name| (*name).to_owned()).collect())?;
    }
    let count = tags.len();
    structure_registry::install_tags(
        tags.into_iter()
            .map(|(name, members)| (name, members.into_boxed_slice()))
            .collect(),
    )?;
    println!("Generación Fabric: {count} etiquetas de estructuras");
    Ok(())
}

fn install_tag_overlay(
    jars: &[(PathBuf, Vec<TagDefinition>)],
    registry: RegistryKey,
    references: &[(&'static str, &'static str)],
    member_id: impl Fn(&str) -> Option<u16>,
    member_name: impl Fn(u16) -> Option<String>,
    label: &str,
) -> Result<()> {
    let definitions = definitions_with_parents(jars, references);
    if definitions.is_empty() {
        return Ok(());
    }
    let tags = resolve_all(&definitions, registry, member_id)?;
    let count = tags.len();
    let tags = tags
        .into_iter()
        .map(|(name, ids)| {
            let vanilla = get_tag_ids(registry, &name).unwrap_or_default();
            let entries = ids
                .into_iter()
                .filter(|id| !vanilla.contains(id))
                .map(|id| member_name(id).ok_or("ID de miembro inválido en etiqueta Fabric"))
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok((name, entries))
        })
        .collect::<Result<Vec<_>>>()?;
    dynamic_tag::register_tags(registry, tags);
    println!("Generación Fabric: {count} etiquetas de {label}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pumpkin_data::dimension::Dimension;
    use pumpkin_util::{
        math::position::BlockPos,
        random::{RandomGenerator, legacy_rand::LegacyRand},
        world_seed::Seed,
    };
    use pumpkin_world::generation::{
        block_predicate::{BlockPredicate, MatchingBlockTagPredicate, OffsetBlocksBlockPredicate},
        feature::features::forest_rock::ForestRockFeature,
        generator::{VanillaGenerator, WorldGenerator},
        proto_chunk::ProtoChunk,
        structure::template::processor::BlockTagFilter,
    };

    #[test]
    fn structure_tag_ids_index_the_same_vanilla_names_as_tag_values() {
        use pumpkin_data::{structures::StructureKeys, tag::get_latest_map};

        let names = StructureKeys::all_names();
        for (tag, (members, ids, _)) in get_latest_map(RegistryKey::WorldgenStructure).entries() {
            assert_eq!(members.len(), ids.len(), "#{tag}");
            for (&member, &id) in members.iter().zip(ids.iter()) {
                assert_eq!(
                    StructureKeys::from_name(member),
                    StructureKeys::from_name(names[usize::from(id)]),
                    "#{tag}: {member}"
                );
            }
        }
    }

    #[test]
    fn item_tags_resolve_across_jars_and_reject_missing_required_members() {
        use pumpkin_data::tag::Taggable;

        fn tagged(name: &str, document: &str) -> TagDefinition {
            let mut definition: TagDefinition = serde_json::from_str(document).unwrap();
            definition.name = name.to_owned();
            definition
        }

        let parent = "test_item_tag:parent";
        let child = "test_item_tag:child";
        let standalone = "test_item_tag:standalone";
        install_items(vec![
            (PathBuf::from("upper.jar"), vec![tagged(parent, r##"{"values":["#test_item_tag:child",{"id":"test_item_tag:optional","required":false}]}"##)]),
            (PathBuf::from("lower.jar"), vec![
                tagged(child, r#"{"values":["minecraft:granite"]}"#),
                tagged(standalone, r#"{"values":["minecraft:stone"]}"#),
            ]),
        ]).unwrap();
        assert_eq!(Item::GRANITE.is_tagged_with(parent), Some(true));
        assert_eq!(Item::STONE.is_tagged_with(standalone), Some(true));
        assert_eq!(Item::STONE.is_tagged_with(parent), Some(false));

        let error = install_items(vec![(
            PathBuf::from("bad.jar"),
            vec![tagged(
                "test_item_tag:invalid",
                r#"{"values":["test_item_tag:required"]}"#,
            )],
        )])
        .unwrap_err()
        .to_string();
        assert!(
            error.contains("bad.jar") && error.contains("test_item_tag:required"),
            "{error}"
        );
        assert_eq!(Item::STONE.is_tagged_with(standalone), Some(true));
        assert_eq!(Item::STONE.is_tagged_with("test_item_tag:invalid"), None);
    }

    #[test]
    fn an_extended_block_tag_changes_feature_placement() {
        let world = WorldGenerator::Noise(Box::new(VanillaGenerator::new_with_settings(
            Seed(881),
            Dimension::THE_END,
            None,
        )));
        let mut chunk = ProtoChunk::new(0, 0, &world);
        chunk.set_block_state(8, 40, 8, Block::END_STONE.default_state);
        // Vanilla `forest_rock`: a `block_blob` on `#forest_rock_can_place_on`, which nests
        // `#base_stone_overworld`.
        let feature = ForestRockFeature {
            state: Block::MOSSY_COBBLESTONE.default_state,
            can_place_on: BlockPredicate::MatchingBlockTag(MatchingBlockTagPredicate {
                offset: OffsetBlocksBlockPredicate { offset: None },
                tag: pumpkin_data::tag::Block::MINECRAFT_FOREST_ROCK_CAN_PLACE_ON,
            }),
        };
        struct Registry;
        impl pumpkin_world::world::WorldPortalExt for Registry {
            fn can_place_at(
                &self,
                _: &Block,
                _: &pumpkin_data::BlockState,
                _: &dyn pumpkin_world::world::BlockAccessor,
                _: &BlockPos,
            ) -> bool {
                true
            }
            fn mirror(
                &self,
                _: &Block,
                state: pumpkin_data::BlockStateId,
                _: pumpkin_data::Mirror,
            ) -> &'static pumpkin_data::BlockState {
                pumpkin_data::BlockState::from_id(state)
            }
            fn rotate(
                &self,
                _: &Block,
                state: pumpkin_data::BlockStateId,
                _: pumpkin_data::Rotation,
            ) -> &'static pumpkin_data::BlockState {
                pumpkin_data::BlockState::from_id(state)
            }
            fn spawn_mobs_for_chunk_generation(
                &self,
                _: &mut dyn pumpkin_world::generation::proto_chunk::GenerationCache,
                _: &'static pumpkin_data::chunk::Biome,
                _: i32,
                _: i32,
            ) {
            }
        }
        let mut random = RandomGenerator::Legacy(LegacyRand::from_seed(10));
        let pos = BlockPos::new(8, 41, 8);
        assert!(!feature.generate(&mut chunk, &Registry, &mut random, pos));
        let filter = || BlockTagFilter::from_tag_str("minecraft:dripstone_replaceable_blocks");
        assert!(!filter().matches(Block::END_STONE.id));

        let mut tag: TagDefinition =
            serde_json::from_str(r#"{"values":["minecraft:end_stone"]}"#).unwrap();
        tag.name = "minecraft:base_stone_overworld".into();
        install_blocks(vec![(PathBuf::from("terrain.jar"), vec![tag])]).unwrap();

        assert!(filter().matches(Block::END_STONE.id));
        assert!(feature.generate(&mut chunk, &Registry, &mut random, pos));
        assert_eq!(
            chunk.get_block_state_raw(8, 41, 8),
            Block::MOSSY_COBBLESTONE.default_state.id
        );
    }
}

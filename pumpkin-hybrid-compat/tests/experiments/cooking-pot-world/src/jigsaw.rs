use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    sync::Arc,
};

use pumpkin_data::{Block, processor_list::StaticProcessorList};
use pumpkin_hybrid_compat::{
    Result,
    worldgen::jigsaw_resources::{
        FabricProcessor, FabricProcessorList, FabricTemplatePool, PoolElement as Definition,
        ProcessorPredicate, Projection, TemplateElement,
    },
};
use pumpkin_world::generation::structure::{
    structures::jigsaw::{
        JigsawProjection, PoolElement, PoolElementKind, ProcessorListRef, TemplatePool,
    },
    template::{
        StructureProcessor, all_template_names,
        processor::{PosRuleTest, ProcessorRule, RuleTest},
    },
};

type ProcessorLists = HashMap<String, Arc<[StructureProcessor]>>;

pub(super) fn processors(
    jars: Vec<(PathBuf, BTreeMap<String, FabricProcessorList>)>,
) -> Result<ProcessorLists> {
    let mut lists = HashMap::new();
    for (jar, definitions) in jars {
        for (id, definition) in definitions {
            let list = definition
                .processors
                .into_iter()
                .map(|FabricProcessor::Rule { rules, .. }| {
                    let rules = rules
                        .into_iter()
                        .map(|rule| {
                            Ok(ProcessorRule {
                                input_predicate: predicate(rule.input_predicate)?,
                                location_predicate: predicate(rule.location_predicate)?,
                                position_predicate: PosRuleTest::AlwaysTrue,
                                output_state: super::material::block_state(rule.output_state)?,
                                block_entity_modifier: None,
                            })
                        })
                        .collect::<Result<_>>()?;
                    Ok(StructureProcessor::Rule(rules))
                })
                .collect::<Result<Arc<[_]>>>()
                .map_err(|error| format!("{}: processor_list {id}: {error}", jar.display()))?;
            if lists.insert(id.clone(), list).is_some() {
                return Err(format!("{}: processor_list {id} duplicada", jar.display()).into());
            }
        }
    }
    Ok(lists)
}

fn predicate(definition: ProcessorPredicate) -> Result<RuleTest> {
    let block_id = |name: &str| {
        Block::from_name(name)
            .map(|block| block.id)
            .ok_or_else(|| format!("bloque {name} desconocido"))
    };
    Ok(match definition {
        ProcessorPredicate::AlwaysTrue {} => RuleTest::AlwaysTrue,
        ProcessorPredicate::BlockMatch { block } => RuleTest::BlockMatch(block_id(&block)?),
        ProcessorPredicate::RandomBlockMatch { block, probability } => RuleTest::RandomBlockMatch {
            block: block_id(&block)?,
            probability,
        },
    })
}

pub(super) fn pools(
    jars: Vec<(PathBuf, BTreeMap<String, FabricTemplatePool>)>,
    templates: &HashMap<String, Arc<[u8]>>,
    processors: &ProcessorLists,
) -> Result<HashMap<String, Arc<TemplatePool>>> {
    let mut pools = HashMap::new();
    for (jar, definitions) in jars {
        for (id, definition) in definitions {
            let elements = definition
                .elements
                .into_iter()
                .map(|entry| {
                    let (kind, projection) = match entry.element {
                        Definition::Empty { .. } => {
                            (PoolElementKind::Empty, JigsawProjection::Rigid)
                        }
                        Definition::Single(element) => {
                            single(element, false, templates, processors)?
                        }
                        Definition::LegacySingle(element) => {
                            single(element, true, templates, processors)?
                        }
                    };
                    Ok(Arc::new(PoolElement {
                        kind,
                        projection,
                        weight: entry.weight,
                    }))
                })
                .collect::<Result<_>>()
                .map_err(|error| format!("{}: template_pool {id}: {error}", jar.display()))?;
            let pool = TemplatePool {
                id: id.clone(),
                fallback: definition.fallback,
                elements,
            };
            if pools.insert(id.clone(), Arc::new(pool)).is_some() {
                return Err(format!("{}: template_pool {id} duplicado", jar.display()).into());
            }
        }
    }
    for (id, pool) in &pools {
        if !pools.contains_key(&pool.fallback) && TemplatePool::discover(&pool.fallback).is_none() {
            return Err(
                format!("template_pool {id}: fallback {} desconocido", pool.fallback).into(),
            );
        }
    }
    Ok(pools)
}

fn single(
    element: TemplateElement,
    legacy: bool,
    templates: &HashMap<String, Arc<[u8]>>,
    processors: &ProcessorLists,
) -> Result<(PoolElementKind, JigsawProjection)> {
    if !templates.contains_key(&element.location)
        && !all_template_names().contains(&element.location.as_str())
    {
        return Err(format!("structure_template {} desconocida", element.location).into());
    }
    if !processors.contains_key(&element.processors)
        && StaticProcessorList::get(&element.processors).is_none()
    {
        return Err(format!("processor_list {} desconocida", element.processors).into());
    }
    Ok((
        PoolElementKind::Single {
            template: element.location,
            resolved_template: None,
            processors: ProcessorListRef::Named(element.processors),
            legacy,
        },
        match element.projection {
            Projection::Rigid => JigsawProjection::Rigid,
            Projection::TerrainMatching => JigsawProjection::TerrainMatching,
        },
    ))
}

use std::{collections::BTreeMap, path::PathBuf};

use pumpkin_data::{
    structure_sets,
    structures::{
        ExclusionZone, FrequencyReductionMethod, RandomSpreadStructurePlacement,
        SpreadType as EngineSpread, StructureKeys, StructurePlacement, StructurePlacementType,
        StructureSet, WeightedEntry,
    },
};
use pumpkin_hybrid_compat::{
    Result,
    checksum::digest,
    worldgen::{FabricStructureSet, FrequencyReduction, SpreadType},
};

pub(super) fn install(
    jars: Vec<(PathBuf, Vec<FabricStructureSet>)>,
    assets: &str,
) -> Result<BTreeMap<String, String>> {
    let mut saved = BTreeMap::new();
    let mut sets = Vec::new();
    for (jar, entries) in jars {
        for set in entries {
            let mut source = serde_json::to_vec(&set)?;
            if set.structures.iter().any(|entry| {
                matches!(
                    StructureKeys::from_name(&entry.structure),
                    Some(StructureKeys::Dynamic(_))
                )
            }) {
                source.extend_from_slice(assets.as_bytes());
            }
            let fingerprint = digest(source.as_slice())?;
            if saved.insert(set.name.clone(), fingerprint).is_some() {
                return Err(format!(
                    "{}: conjunto de estructuras {} duplicado",
                    jar.display(),
                    set.name
                )
                .into());
            }
            let structures = set
                .structures
                .into_iter()
                .map(|entry| {
                    let name = entry
                        .structure
                        .strip_prefix("minecraft:")
                        .unwrap_or(&entry.structure);
                    let structure = StructureKeys::from_name(name).ok_or_else(|| {
                        format!(
                            "{}: conjunto {} requiere la estructura {}",
                            jar.display(),
                            set.name,
                            entry.structure
                        )
                    })?;
                    Ok(WeightedEntry {
                        structure,
                        weight: entry.weight,
                    })
                })
                .collect::<std::result::Result<Vec<_>, String>>()?;
            let placement = set.placement;
            let set_data = StructureSet {
                structures: structures.leak(),
                placement: StructurePlacement {
                    salt: placement.salt as u32,
                    frequency: placement.frequency,
                    frequency_reduction_method: placement.frequency_reduction_method.map(
                        |method| match method {
                            FrequencyReduction::Default => FrequencyReductionMethod::Default,
                            FrequencyReduction::LegacyType1 => {
                                FrequencyReductionMethod::LegacyType1
                            }
                            FrequencyReduction::LegacyType2 => {
                                FrequencyReductionMethod::LegacyType2
                            }
                            FrequencyReduction::LegacyType3 => {
                                FrequencyReductionMethod::LegacyType3
                            }
                        },
                    ),
                    exclusion_zone: placement.exclusion_zone.map(|zone| ExclusionZone {
                        other_set: zone.other_set.leak(),
                        chunk_count: zone.chunk_count,
                    }),
                    placement_type: StructurePlacementType::RandomSpread(
                        RandomSpreadStructurePlacement {
                            spacing: placement.spacing,
                            separation: placement.separation,
                            spread_type: placement.spread_type.map(|spread| match spread {
                                SpreadType::Linear => EngineSpread::Linear,
                                SpreadType::Triangular => EngineSpread::Triangular,
                            }),
                        },
                    ),
                },
            };
            sets.push((set.name, set_data));
        }
    }
    if !sets.is_empty() {
        structure_sets::install(sets)?;
        println!(
            "Generación Fabric: {} conjuntos de estructuras",
            saved.len()
        );
    }
    Ok(saved)
}

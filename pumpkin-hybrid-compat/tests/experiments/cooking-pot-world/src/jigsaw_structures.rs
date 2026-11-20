use std::{collections::BTreeMap, path::PathBuf};

use pumpkin_data::{
    biome_registry,
    structure_registry::{self, Registration},
    structures::{
        GenerationStep, HeightProvider, Structure, StructureType, TerrainAdaptation,
        UniformHeightProvider,
    },
    tag::{RegistryKey, get_tag_ids},
};
use pumpkin_hybrid_compat::{
    Result,
    worldgen::{
        VerticalAnchor,
        jigsaw_structure::{
            BiomeSelection, FabricStructure, HeightProvider as Height, JigsawStructure,
            LiquidSettings, StartHeight, SurfaceHeightmap, TerrainAdaptation as Terrain,
        },
    },
};
use pumpkin_util::y_offset::{AboveBottom, Absolute, BelowTop, YOffset};
use pumpkin_world::generation::structure::structures::jigsaw::TemplatePool;

pub(super) fn install(
    jars: Vec<(PathBuf, BTreeMap<String, FabricStructure>)>,
    has_pool: impl Fn(&str) -> bool,
) -> Result<()> {
    let mut entries = Vec::new();
    for (jar, definitions) in jars {
        for (id, FabricStructure::Jigsaw(definition)) in definitions {
            let compiled = compile(definition, &has_pool)
                .map_err(|error| format!("{}: structure {id}: {error}", jar.display()))?;
            entries.push((id, compiled));
        }
    }
    if !entries.is_empty() {
        println!("Generación Fabric: {} estructuras jigsaw", entries.len());
        structure_registry::install(entries)?;
    }
    Ok(())
}

pub(super) fn resolve_biomes(selection: BiomeSelection) -> Result<Vec<u16>> {
    let biome_id = |name: &str| {
        biome_registry::by_name(name)
            .map(|biome| u16::from(biome.id))
            .ok_or_else(|| format!("bioma {name} desconocido"))
    };
    Ok(match selection {
        BiomeSelection::Id(id) => {
            if let Some(tag) = id.strip_prefix('#') {
                get_tag_ids(RegistryKey::WorldgenBiome, tag)
                    .ok_or_else(|| format!("etiqueta de biomas {id} desconocida"))?
                    .to_vec()
            } else {
                vec![biome_id(&id)?]
            }
        }
        BiomeSelection::List(ids) => ids
            .iter()
            .map(|id| biome_id(id))
            .collect::<std::result::Result<Vec<_>, _>>()?,
    })
}

fn compile(definition: JigsawStructure, has_pool: &impl Fn(&str) -> bool) -> Result<Registration> {
    if !has_pool(&definition.start_pool) && TemplatePool::discover(&definition.start_pool).is_none()
    {
        return Err(format!("template_pool {} desconocido", definition.start_pool).into());
    }
    let biomes = resolve_biomes(definition.biomes)?;
    let offset = |anchor| match anchor {
        VerticalAnchor::Absolute { absolute } => YOffset::Absolute(Absolute { absolute }),
        VerticalAnchor::AboveBottom { above_bottom } => {
            YOffset::AboveBottom(AboveBottom { above_bottom })
        }
        VerticalAnchor::BelowTop { below_top } => YOffset::BelowTop(BelowTop { below_top }),
    };
    let (min, max) = match definition.start_height {
        StartHeight::Anchor(anchor) | StartHeight::Provider(Height::Constant { value: anchor }) => {
            (offset(anchor.clone()), offset(anchor))
        }
        StartHeight::Provider(Height::Uniform {
            min_inclusive,
            max_inclusive,
        }) => (offset(min_inclusive), offset(max_inclusive)),
    };
    Ok(Registration {
        biomes,
        structure: Structure {
            biomes: "",
            step: GenerationStep::SurfaceStructures,
            start_pool: Some(definition.start_pool.leak()),
            start_jigsaw_name: definition.start_jigsaw_name.map(|id| &*id.leak()),
            size: Some(definition.size),
            terrain_adaptation: match definition.terrain_adaptation {
                Terrain::None => TerrainAdaptation::None,
                Terrain::BeardThin => TerrainAdaptation::BeardThin,
                Terrain::BeardBox => TerrainAdaptation::BeardBox,
                Terrain::Bury => TerrainAdaptation::Bury,
                Terrain::Encapsulate => TerrainAdaptation::Encapsulate,
            },
            start_height: Some(HeightProvider::Uniform(UniformHeightProvider {
                min_inclusive: min,
                max_inclusive: max,
            })),
            project_start_to_heightmap: definition.project_start_to_heightmap.map(|projection| {
                match projection {
                    SurfaceHeightmap::WorldSurface => "WORLD_SURFACE",
                    SurfaceHeightmap::WorldSurfaceWg => "WORLD_SURFACE_WG",
                }
            }),
            max_distance_from_center: Some(definition.max_distance_from_center),
            liquid_settings: definition.liquid_settings.map(|setting| match setting {
                LiquidSettings::ApplyWaterlogging => "apply_waterlogging",
                LiquidSettings::IgnoreWaterlogging => "ignore_waterlogging",
            }),
            dimension_padding: definition.dimension_padding,
            use_expansion_hack: Some(definition.use_expansion_hack),
            pool_aliases: &[],
            spawn_overrides: &[],
            is_beached: None,
            mineshaft_type: None,
            biome_temp: None,
            cluster_probability: None,
            large_probability: None,
            structure_type: StructureType::Jigsaw,
        },
    })
}

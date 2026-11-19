use pumpkin_core::server::AdditionalDimension;
use pumpkin_data::{
    Block,
    chunk::Biome,
    dimension::Dimension,
    packet::CURRENT_MC_VERSION,
    registry::{Registry, RegistryEntryData},
};
use pumpkin_hybrid_compat::{
    Result,
    checksum::digest,
    worldgen::{FlatDimension, mining_dimensions},
};
use pumpkin_nbt::{Nbt, NbtCompound};
use pumpkin_util::math::int_provider::IntProvider;
use pumpkin_world::world_info::{Dimension as GeneratorDefinition, Generator, GeneratorSettings};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub(super) struct LoadedDimensions {
    pub entries: Vec<AdditionalDimension>,
    pub saved: BTreeMap<String, String>,
    pub has_mining: bool,
}

pub(super) fn load(
    mining: Option<&Path>,
    mut custom: Vec<FlatDimension>,
) -> Result<LoadedDimensions> {
    let mut definitions = mining
        .map(mining_dimensions)
        .transpose()?
        .unwrap_or_default();
    let mut names: BTreeSet<String> = definitions.iter().map(|dim| dim.name.clone()).collect();
    let mut types: BTreeSet<String> = definitions
        .iter()
        .map(|dim| dim.type_name.clone())
        .collect();
    let mut saved = BTreeMap::new();
    custom.sort_unstable_by(|left, right| left.name.cmp(&right.name));
    for definition in &custom {
        if !names.insert(definition.name.clone()) || !types.insert(definition.type_name.clone()) {
            return Err(format!(
                "{}: dimensión o tipo de dimensión duplicado",
                definition.name
            )
            .into());
        }
        saved.insert(
            definition.name.clone(),
            digest(serde_json::to_vec(definition)?.as_slice())?,
        );
    }
    definitions.append(&mut custom);
    if definitions.is_empty() {
        return Ok(LoadedDimensions {
            entries: Vec::new(),
            saved,
            has_mining: false,
        });
    }
    let base = Registry::get_synced(CURRENT_MC_VERSION)
        .into_iter()
        .find(|registry| registry.registry_id == "minecraft:dimension_type")
        .ok_or("Falta el registro Java de tipos de dimensión")?
        .registry_entries
        .len();
    let entries = definitions
        .into_iter()
        .enumerate()
        .map(|(index, definition)| {
            let generator: Generator = serde_json::from_value(definition.generator)?;
            let properties = definition.properties;
            let Some(GeneratorSettings::Compound(settings)) = &generator.settings else {
                return Err(format!("{}: faltan los ajustes planos", definition.name).into());
            };
            let settings: pumpkin_world::world_info::FlatPresetSettings =
                serde_json::from_value(settings.clone())?;
            if settings.layers.is_empty()
                || settings
                    .layers
                    .iter()
                    .any(|layer| layer.height <= 0 || Block::from_name(&layer.block).is_none())
                || settings
                    .layers
                    .iter()
                    .map(|layer| i64::from(layer.height))
                    .sum::<i64>()
                    > i64::from(properties.height)
                || Biome::from_name(settings.biome.trim_start_matches("minecraft:")).is_none()
                || properties.min_y < -128
                || properties.min_y > 112
                || properties.min_y % 16 != 0
                || !(16..=384).contains(&properties.height)
                || properties.height % 16 != 0
                || !(0..=properties.height).contains(&properties.logical_height)
                || !(0.00001..=30_000_000.0).contains(&properties.coordinate_scale)
                || !(0.0..=1.0).contains(&properties.ambient_light)
                || !(0..=15).contains(&properties.monster_spawn_light_level)
                || properties.monster_spawn_block_light_limit > 15
                || properties.has_ender_dragon_fight
                || properties.infiniburn != "#minecraft:infiniburn_overworld"
            {
                return Err(
                    format!("{}: ajustes de dimensión fuera del perfil", definition.name).into(),
                );
            }

            let mut tag = NbtCompound::new();
            tag.put_bool("has_skylight", properties.has_skylight);
            tag.put_bool("has_ceiling", properties.has_ceiling);
            tag.put_bool("has_ender_dragon_fight", properties.has_ender_dragon_fight);
            tag.put_double("coordinate_scale", properties.coordinate_scale);
            tag.put_int("min_y", properties.min_y);
            tag.put_int("height", properties.height);
            tag.put_int("logical_height", properties.logical_height);
            tag.put_float("ambient_light", properties.ambient_light);
            tag.put_string("infiniburn", properties.infiniburn);
            tag.put_int(
                "monster_spawn_light_level",
                properties.monster_spawn_light_level,
            );
            tag.put_int(
                "monster_spawn_block_light_limit",
                i32::from(properties.monster_spawn_block_light_limit),
            );

            Ok(AdditionalDimension {
                dimension: Dimension {
                    id: u8::try_from(base + index)?,
                    minecraft_name: definition.name.leak(),
                    min_y: properties.min_y,
                    height: properties.height,
                    logical_height: properties.logical_height,
                    coordinate_scale: properties.coordinate_scale,
                    has_skylight: properties.has_skylight,
                    has_ceiling: properties.has_ceiling,
                    ambient_light: properties.ambient_light,
                    monster_spawn_light_level: IntProvider::Constant(
                        properties.monster_spawn_light_level,
                    ),
                    monster_spawn_block_light_limit: properties.monster_spawn_block_light_limit,
                    timelines: None,
                    ..Dimension::OVERWORLD
                },
                generator: GeneratorDefinition {
                    generator,
                    dimension_type: definition.type_name.clone(),
                },
                registry_entry: RegistryEntryData {
                    entry_id: definition.type_name,
                    data: Some(
                        Nbt::new(String::new(), tag)
                            .write_unnamed()
                            .to_vec()
                            .into_boxed_slice(),
                    ),
                },
            })
        })
        .collect::<Result<_>>()?;
    Ok(LoadedDimensions {
        entries,
        saved,
        has_mining: mining.is_some(),
    })
}

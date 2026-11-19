use pumpkin_core::server::AdditionalDimension;
use pumpkin_data::{
    Block, biome_registry,
    dimension::Dimension,
    material_rule::MaterialRule,
    noise_router::BaseNoiseRouters,
    noise_settings::NoiseSettings,
    packet::CURRENT_MC_VERSION,
    registry::{Registry, RegistryEntryData},
};
use pumpkin_hybrid_compat::{
    Result,
    checksum::digest,
    worldgen::{DimensionDefinition, mining_dimensions},
};
use pumpkin_nbt::{Nbt, NbtCompound};
use pumpkin_util::math::int_provider::IntProvider;
use pumpkin_world::generation::generator::custom_noise_settings;
use pumpkin_world::world_info::{
    BiomeSource, Dimension as GeneratorDefinition, FlatPresetSettings, Generator, GeneratorSettings,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub(super) struct LoadedDimensions {
    pub entries: Vec<AdditionalDimension>,
    pub saved: BTreeMap<String, String>,
    pub has_mining: bool,
}

fn validate_generator(generator: &Generator, min_y: i32, height: i32) -> Result<()> {
    match (&generator.settings, generator.generator_type.as_str()) {
        (Some(GeneratorSettings::Compound(settings)), "minecraft:flat") => {
            let settings: FlatPresetSettings = serde_json::from_value(settings.clone())?;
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
                    > i64::from(height)
                || biome_registry::by_name(&settings.biome).is_none()
            {
                return Err("capas o bioma plano fuera del perfil".into());
            }
        }
        (Some(GeneratorSettings::Reference(name)), "minecraft:noise") => {
            let settings = custom_noise_settings(name)
                .map(|custom| &custom.settings)
                .or_else(|| {
                    NoiseSettings::from_name(name).filter(|_| {
                        BaseNoiseRouters::from_name(name).is_some()
                            && MaterialRule::from_name(name).is_some()
                    })
                })
                .ok_or_else(|| format!("ajustes de ruido {name} no implementados por el motor"))?;
            if i32::from(settings.shape.min_y) != min_y || i32::from(settings.shape.height) > height
            {
                return Err(format!(
                    "la dimensión no contiene el rango vertical de {name} con el mismo min_y"
                )
                .into());
            }
            if let Some(BiomeSource::Fixed { biome, .. }) = &generator.biome_source
                && biome_registry::by_name(biome).is_none()
            {
                return Err(format!("bioma fijo {biome} desconocido").into());
            }
            if let Some(BiomeSource::WithParameters { biomes, .. }) = &generator.biome_source {
                pumpkin_world::biome::explicit_biome_parameters(biomes)?;
            }
        }
        _ => return Err("ajustes del generador fuera del perfil".into()),
    }
    Ok(())
}

pub(super) fn load(
    mining: Option<&Path>,
    mut custom: Vec<DimensionDefinition>,
    noise: &BTreeMap<String, String>,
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
        let noise_fingerprint = definition.generator["settings"]
            .as_str()
            .and_then(|name| noise.get(name));
        let bytes = if let Some(fingerprint) = noise_fingerprint {
            serde_json::to_vec(&(definition, fingerprint))?
        } else {
            serde_json::to_vec(definition)?
        };
        saved.insert(definition.name.clone(), digest(bytes.as_slice())?);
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
    let mut next_type = base;
    let entries = definitions
        .into_iter()
        .map(|definition| {
            let generator: Generator = serde_json::from_value(definition.generator)?;
            let generator = GeneratorDefinition {
                generator,
                dimension_type: definition.type_name,
            };
            let Some(properties) = definition.properties else {
                let dimension = Dimension::from_name(&definition.name)
                    .ok_or_else(|| format!("{}: dimensión vanilla desconocida", definition.name))?
                    .clone();
                validate_generator(&generator.generator, dimension.min_y, dimension.height)
                    .map_err(|error| format!("{}: {error}", definition.name))?;
                return Ok(AdditionalDimension {
                    dimension,
                    generator,
                    registry_entry: None,
                });
            };
            let infiniburn = match properties.infiniburn.as_str() {
                "#minecraft:infiniburn_overworld" => "#minecraft:infiniburn_overworld",
                "#minecraft:infiniburn_nether" => "#minecraft:infiniburn_nether",
                "#minecraft:infiniburn_end" => "#minecraft:infiniburn_end",
                _ => {
                    return Err(
                        format!("{}: etiqueta infiniburn desconocida", definition.name).into(),
                    );
                }
            };
            if properties.min_y < -128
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
            {
                return Err(
                    format!("{}: ajustes de dimensión fuera del perfil", definition.name).into(),
                );
            }
            validate_generator(&generator.generator, properties.min_y, properties.height)
                .map_err(|error| format!("{}: {error}", definition.name))?;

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

            let id = u8::try_from(next_type)?;
            next_type += 1;
            let registry_entry = RegistryEntryData {
                entry_id: generator.dimension_type.clone(),
                data: Some(
                    Nbt::new(String::new(), tag)
                        .write_unnamed()
                        .to_vec()
                        .into_boxed_slice(),
                ),
            };
            Ok(AdditionalDimension {
                dimension: Dimension {
                    id,
                    minecraft_name: definition.name.leak(),
                    min_y: properties.min_y,
                    height: properties.height,
                    logical_height: properties.logical_height,
                    coordinate_scale: properties.coordinate_scale,
                    has_skylight: properties.has_skylight,
                    has_ceiling: properties.has_ceiling,
                    infiniburn,
                    ambient_light: properties.ambient_light,
                    monster_spawn_light_level: IntProvider::Constant(
                        properties.monster_spawn_light_level,
                    ),
                    monster_spawn_block_light_limit: properties.monster_spawn_block_light_limit,
                    timelines: None,
                    ..Dimension::OVERWORLD
                },
                generator,
                registry_entry: Some(registry_entry),
            })
        })
        .collect::<Result<_>>()?;
    Ok(LoadedDimensions {
        entries,
        saved,
        has_mining: mining.is_some(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pumpkin_world::world_info::{WorldGenSettings, data_files};
    use serde_json::json;

    #[test]
    fn round_trips_climate_points_and_rejects_invalid_ranges() {
        let mut definition = json!({
            "type": "minecraft:the_end",
            "generator": {
                "type": "minecraft:noise",
                "settings": "minecraft:end",
                "biome_source": {
                    "type": "minecraft:multi_noise",
                    "biomes": [{
                        "biome": "minecraft:end_midlands",
                        "parameters": {
                            "temperature": 0, "humidity": [-1, 0.2], "continentalness": 0,
                            "erosion": { "min": -0.1, "max": 0 }, "depth": 0, "weirdness": 0,
                            "offset": 0.5
                        }
                    }]
                }
            }
        });
        let valid: GeneratorDefinition = serde_json::from_value(definition.clone()).unwrap();
        validate_generator(&valid.generator, 0, 256).unwrap();
        let saved = tempfile::tempdir().unwrap();
        let settings = WorldGenSettings {
            seed: 881,
            dimensions: [("minecraft:the_end".to_owned(), valid)].into(),
        };
        data_files::write_world_gen_settings(saved.path(), &settings, 5023).unwrap();
        assert_eq!(
            data_files::read_world_gen_settings(saved.path()).unwrap(),
            settings,
        );

        let source = &mut definition["generator"]["biome_source"]["biomes"][0];
        source["parameters"]["erosion"] = json!([1.0, -1.0]);
        let invalid: GeneratorDefinition = serde_json::from_value(definition).unwrap();
        let error = validate_generator(&invalid.generator, 0, 256).unwrap_err();
        assert!(error.to_string().contains("parameters.erosion"));
    }
}

use pumpkin_core::{
    data::datapack::dynamic_registry_loader::json_to_nbt_tag, server::AdditionalDimension,
};
use pumpkin_data::{
    Block, biome_registry,
    dimension::{BedRule, BedRuleOption, Dimension},
    material_rule::MaterialRule,
    noise_router::BaseNoiseRouters,
    noise_settings::NoiseSettings,
    packet::CURRENT_MC_VERSION,
    registry::{Registry, RegistryEntryData},
};
use pumpkin_hybrid_compat::{
    Result,
    checksum::digest,
    worldgen::{
        BedRuleChoice, DimensionBedRule, DimensionDefinition, DimensionProperties,
        VanillaDimensionHeight, mining_dimensions,
    },
};
use pumpkin_nbt::{Nbt, NbtCompound, deserializer::NbtReadHelperJava, tag::NbtTag};
use pumpkin_util::world_seed::Seed;
use pumpkin_world::generation::generator::custom_noise_settings;
use pumpkin_world::world_info::{
    BiomeSource, Dimension as GeneratorDefinition, FlatPresetSettings, Generator,
    GeneratorSettings, WorldGenSettings,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Cursor,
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
            let noise_min_y = i32::from(settings.shape.min_y);
            let noise_top = noise_min_y + i32::from(settings.shape.height);
            if noise_min_y < min_y || noise_top > min_y + height {
                return Err(format!("la dimensión no contiene el rango vertical de {name}").into());
            }
            if let Some(BiomeSource::Fixed { biome, .. }) = &generator.biome_source {
                let biome = biome_registry::by_name(biome)
                    .ok_or_else(|| format!("bioma fijo {biome} desconocido"))?;
                pumpkin_world::generation::validate_biome_feature_order(&[biome])?;
            }
            if let Some(BiomeSource::WithParameters { biomes, .. }) = &generator.biome_source {
                let mut seen = BTreeSet::new();
                let biomes = pumpkin_world::biome::explicit_biome_parameters(biomes)?
                    .into_iter()
                    .filter_map(|(_, biome)| seen.insert(biome.id).then_some(biome))
                    .collect::<Vec<_>>();
                pumpkin_world::generation::validate_biome_feature_order(&biomes)?;
            }
        }
        _ => return Err("ajustes del generador fuera del perfil".into()),
    }
    Ok(())
}

pub(super) fn link_dimension_types(
    dimensions: &mut [DimensionDefinition],
    mut types: BTreeMap<String, DimensionProperties>,
) -> Result<()> {
    if types.is_empty() {
        return Ok(());
    }
    dimensions.sort_unstable_by(|left, right| left.name.cmp(&right.name));
    for dimension in dimensions {
        let Some(properties) = types.remove(&dimension.type_name) else {
            continue;
        };
        if dimension.properties.replace(properties).is_some() {
            return Err(format!("dimension_type {} duplicado", dimension.type_name).into());
        }
    }
    // shortcut: types no dimension uses are dropped instead of sent to the client registry;
    // nothing reads them until a mod creates dimensions at runtime.
    Ok(())
}

pub(super) fn load(
    mining: Option<&Path>,
    mut custom: Vec<DimensionDefinition>,
    mut heights: BTreeMap<String, VanillaDimensionHeight>,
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
    if !noise.is_empty() || !heights.is_empty() {
        for (name, vanilla) in WorldGenSettings::new(Seed(0)).dimensions {
            let overridden_noise = matches!(&vanilla.generator.settings,
                Some(GeneratorSettings::Reference(settings)) if noise.contains_key(settings));
            if (overridden_noise || heights.contains_key(&vanilla.dimension_type))
                && !custom.iter().any(|dimension| dimension.name == name)
            {
                custom.push(DimensionDefinition {
                    name,
                    type_name: vanilla.dimension_type,
                    generator: serde_json::to_value(vanilla.generator)?,
                    properties: None,
                });
            }
        }
    }
    let mut saved = BTreeMap::new();
    custom.sort_unstable_by(|left, right| left.name.cmp(&right.name));
    let declared_types: BTreeMap<_, _> = custom
        .iter()
        .filter(|definition| !definition.type_name.starts_with("minecraft:"))
        .filter_map(|definition| {
            Some((
                definition.type_name.as_str(),
                definition.properties.as_ref()?,
            ))
        })
        .collect();
    for definition in &custom {
        if !names.insert(definition.name.clone())
            || (!reuses_type(definition) && !types.insert(definition.type_name.clone()))
        {
            return Err(format!(
                "{}: dimensión o tipo de dimensión duplicado",
                definition.name
            )
            .into());
        }
        let noise_fingerprint = definition.noise_settings().and_then(|name| {
            noise.get(name).or_else(|| {
                if name.contains(':') {
                    None
                } else {
                    noise.get(&format!("minecraft:{name}"))
                }
            })
        });
        let shared_properties = declared_types
            .get(definition.type_name.as_str())
            .filter(|_| definition.properties.is_none());
        // A range a mod's `DimensionType` handlers give comes from the mod on each start, as
        // vanilla reads dimension types from the registry: the world does not keep it.
        let bytes = if let Some(height) = heights
            .get(&definition.type_name)
            .filter(|height| !height.environment.is_null())
        {
            serde_json::to_vec(&(
                definition,
                noise_fingerprint,
                height.height,
                height.logical_height,
                height.min_y,
            ))?
        } else if let Some(properties) = shared_properties {
            serde_json::to_vec(&(definition, properties, noise_fingerprint))?
        } else if let Some(fingerprint) = noise_fingerprint {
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
    let registry = Registry::get_synced(CURRENT_MC_VERSION)
        .into_iter()
        .find(|registry| registry.registry_id == "minecraft:dimension_type")
        .ok_or("Falta el registro Java de tipos de dimensión")?
        .registry_entries;
    let mut next_id = registry.len();
    let (borrowed, definitions) = definitions.into_iter().partition::<Vec<_>, _>(reuses_type);
    let mut entries = definitions
        .into_iter()
        .map(|definition| {
            let mut generator: Generator = serde_json::from_value(definition.generator)?;
            if let Some(GeneratorSettings::Reference(name)) = &mut generator.settings
                && !name.contains(':')
            {
                let canonical = format!("minecraft:{name}");
                if noise.contains_key(&canonical) {
                    *name = canonical;
                }
            }
            let generator = GeneratorDefinition {
                generator,
                dimension_type: definition.type_name,
            };
            if let Some(height) = heights.remove(&generator.dimension_type) {
                if definition.properties.is_some() {
                    return Err(format!(
                        "{}: tipo de dimensión duplicado",
                        generator.dimension_type
                    )
                    .into());
                }
                return height_override(&definition.name, generator, height, &registry);
            }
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
            let vanilla = Dimension::from_name(&definition.name).cloned();
            let vanilla_dragon_fight = vanilla.as_ref() == Some(&Dimension::THE_END);
            // The profile checks that the block tag exists; mod tags are as valid as vanilla ones.
            let infiniburn: &'static str = match properties.infiniburn.as_str() {
                "#minecraft:infiniburn_overworld" => "#minecraft:infiniburn_overworld",
                "#minecraft:infiniburn_nether" => "#minecraft:infiniburn_nether",
                "#minecraft:infiniburn_end" => "#minecraft:infiniburn_end",
                tag if tag.starts_with('#') => Box::leak(tag.to_owned().into_boxed_str()),
                _ => {
                    return Err(
                        format!("{}: etiqueta infiniburn desconocida", definition.name).into(),
                    );
                }
            };
            if properties.min_y < -128
                || properties.min_y > 112
                || properties.min_y % 16 != 0
                || !(16..=4064).contains(&properties.height)
                || properties.min_y + properties.height > 2032
                || properties.height % 16 != 0
                || !(0..=properties.height).contains(&properties.logical_height)
                || !(0.00001..=30_000_000.0).contains(&properties.coordinate_scale)
                || !(0.0..=1.0).contains(&properties.ambient_light)
                || properties.monster_spawn_block_light_limit > 15
                || properties.has_ender_dragon_fight != vanilla_dragon_fight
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
            tag.put_string("infiniburn", properties.infiniburn.clone());
            tag.put(
                "monster_spawn_light_level",
                json_to_nbt_tag(&properties.monster_spawn_light_level.definition),
            );
            tag.put_int(
                "monster_spawn_block_light_limit",
                i32::from(properties.monster_spawn_block_light_limit),
            );

            let id = if let Some(vanilla) = &vanilla {
                let slot = registry
                    .iter()
                    .position(|entry| entry.entry_id == generator.dimension_type)
                    .ok_or_else(|| {
                        format!(
                            "tipo vanilla {} ausente del registro Java",
                            generator.dimension_type
                        )
                    })?;
                if usize::from(vanilla.id) != slot {
                    return Err(format!(
                        "ID de dimensión fuera del registro Java {}",
                        generator.dimension_type
                    )
                    .into());
                }
                vanilla.id
            } else {
                let id = u8::try_from(next_id)?;
                next_id += 1;
                id
            };
            let mut dimension = Dimension {
                id,
                java_type_id: id,
                minecraft_name: definition.name.leak(),
                min_y: properties.min_y,
                height: properties.height,
                logical_height: properties.logical_height,
                coordinate_scale: properties.coordinate_scale,
                has_skylight: properties.has_skylight,
                has_ceiling: properties.has_ceiling,
                infiniburn,
                ambient_light: properties.ambient_light,
                monster_spawn_light_level: properties.monster_spawn_light_level.provider.clone(),
                monster_spawn_block_light_limit: properties.monster_spawn_block_light_limit,
                timelines: None,
                ..vanilla.unwrap_or(Dimension::OVERWORLD)
            };
            write_dimension_metadata(&properties, &mut dimension, &mut tag)
                .map_err(|error| format!("{}: {error}", dimension.minecraft_name))?;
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
                dimension,
                generator,
                registry_entry: Some(registry_entry),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    for definition in borrowed {
        let vanilla = Dimension::from_name(&definition.type_name).filter(|dimension| {
            registry
                .get(usize::from(dimension.java_type_id))
                .is_some_and(|entry| entry.entry_id == definition.type_name)
        });
        let template = entries
            .iter()
            .find(|entry| {
                entry
                    .registry_entry
                    .as_ref()
                    .is_some_and(|registered| registered.entry_id == definition.type_name)
            })
            .map(|entry| &entry.dimension)
            .or(vanilla)
            .ok_or_else(|| {
                format!(
                    "{}: tipo de dimensión desconocido {}",
                    definition.name, definition.type_name
                )
            })?;
        let generator = serde_json::from_value(definition.generator)?;
        validate_generator(&generator, template.min_y, template.height)
            .map_err(|error| format!("{}: {error}", definition.name))?;
        let dimension = Dimension {
            id: u8::try_from(next_id)?,
            minecraft_name: definition.name.leak(),
            ..template.clone()
        };
        next_id += 1;
        entries.push(AdditionalDimension {
            dimension,
            generator: GeneratorDefinition {
                generator,
                dimension_type: definition.type_name,
            },
            registry_entry: None,
        });
    }
    Ok(LoadedDimensions {
        entries,
        saved,
        has_mining: mining.is_some(),
    })
}

fn reuses_type(definition: &DimensionDefinition) -> bool {
    definition.properties.is_none()
        && (definition.name != definition.type_name || !definition.name.starts_with("minecraft:"))
}

fn height_override(
    name: &str,
    generator: GeneratorDefinition,
    override_height: VanillaDimensionHeight,
    registry: &[RegistryEntryData],
) -> Result<AdditionalDimension> {
    let mut dimension = Dimension::from_name(name)
        .filter(|dimension| dimension.minecraft_name == generator.dimension_type)
        .ok_or_else(|| format!("{name}: el tipo independiente requiere su dimensión vanilla"))?
        .clone();
    let data = registry
        .get(usize::from(dimension.id))
        .filter(|entry| entry.entry_id == generator.dimension_type)
        .and_then(|entry| entry.data.as_deref())
        .ok_or_else(|| {
            format!("{name}: falta el tipo de dimensión original en el registro Java")
        })?;
    let mut tag = Nbt::read_unnamed(&mut NbtReadHelperJava::new(Cursor::new(data)))?.root_tag;
    // A range a mod's handlers give the type keeps the vanilla environment: nothing to compare.
    let environment = if override_height.environment.is_null() {
        tag.clone()
    } else {
        let NbtTag::Compound(environment) = json_to_nbt_tag(&override_height.environment) else {
            return Err(format!("{name}: tipo de dimensión inválido").into());
        };
        environment
    };
    for field in tag.child_tags.keys().chain(environment.child_tags.keys()) {
        if matches!(field.as_ref(), "height" | "logical_height")
            || field.as_ref() == "min_y" && override_height.min_y.is_some()
        {
            continue;
        }
        if !tag
            .child_tags
            .get(field)
            .zip(environment.child_tags.get(field))
            .is_some_and(|(original, actual)| same_environment(original, actual))
        {
            return Err(format!("{name}: {field} difiere del tipo vanilla. El tipo vanilla admite min_y, height y logical_height").into());
        }
    }
    let min_y = override_height.min_y.unwrap_or(dimension.min_y);
    validate_generator(&generator.generator, min_y, override_height.height)
        .map_err(|error| format!("{name}: {error}"))?;
    dimension.min_y = min_y;
    tag.put_int("min_y", min_y);
    dimension.height = override_height.height;
    dimension.logical_height = override_height.logical_height;
    tag.put_int("height", dimension.height);
    tag.put_int("logical_height", dimension.logical_height);
    Ok(AdditionalDimension {
        dimension,
        registry_entry: Some(RegistryEntryData {
            entry_id: generator.dimension_type.clone(),
            data: Some(Nbt::from(tag).write_unnamed().to_vec().into_boxed_slice()),
        }),
        generator,
    })
}

fn number(tag: &NbtTag) -> Option<f64> {
    match tag {
        NbtTag::Byte(value) => Some(f64::from(*value)),
        NbtTag::Short(value) => Some(f64::from(*value)),
        NbtTag::Int(value) => Some(f64::from(*value)),
        NbtTag::Long(value) => Some(*value as f64),
        NbtTag::Float(value) => Some(f64::from(*value)),
        NbtTag::Double(value) => Some(*value),
        _ => None,
    }
}

fn same_environment(original: &NbtTag, actual: &NbtTag) -> bool {
    match (original, actual) {
        (NbtTag::Compound(original), NbtTag::Compound(actual)) => {
            original.child_tags.len() == actual.child_tags.len()
                && original.child_tags.iter().all(|(key, value)| {
                    actual
                        .child_tags
                        .get(key)
                        .is_some_and(|other| same_environment(value, other))
                })
        }
        (NbtTag::List(original), NbtTag::List(actual)) => {
            original.len() == actual.len()
                && original
                    .iter()
                    .zip(actual)
                    .all(|(left, right)| same_environment(left, right))
        }
        // The codec reads any JSON number into the field's type, so `0` equals vanilla's `0.0f`.
        (left, right) if number(left).is_some() && number(right).is_some() => {
            let (left_value, right_value) = (
                number(left).unwrap_or_default(),
                number(right).unwrap_or_default(),
            );
            if matches!(left, NbtTag::Float(_)) || matches!(right, NbtTag::Float(_)) {
                left_value as f32 == right_value as f32
            } else {
                left_value == right_value
            }
        }
        (NbtTag::String(left), NbtTag::String(right))
            if left.len() == 7
                && left.starts_with('#')
                && left[1..].bytes().all(|byte| byte.is_ascii_hexdigit()) =>
        {
            left.eq_ignore_ascii_case(right)
        }
        (left, right) => left == right,
    }
}

fn write_dimension_metadata(
    properties: &DimensionProperties,
    dimension: &mut Dimension,
    tag: &mut NbtCompound,
) -> Result<()> {
    dimension.has_fixed_time = properties.has_fixed_time.unwrap_or(false);
    if let Some(fixed) = properties.has_fixed_time {
        tag.put_bool("has_fixed_time", fixed);
    }
    if let Some(value) = &properties.skybox {
        if !["end", "none", "overworld"].contains(&value.as_str()) {
            return Err(format!("skybox fuera del contrato de dimensión {value}").into());
        }
        tag.put_string("skybox", value.clone());
    }
    for (key, value) in [
        ("default_clock", &properties.default_clock),
        ("timelines", &properties.timelines),
    ] {
        if let Some(value) = value {
            tag.put_string(key, value.clone());
        }
    }
    dimension.timelines = properties.timelines.clone().map(|value| &*value.leak());
    if let Some(attributes) = &properties.attributes {
        for (color, field) in [
            (&attributes.sky_color, &mut dimension.sky_color),
            (&attributes.fog_color, &mut dimension.fog_color),
            (
                &attributes.ambient_light_color,
                &mut dimension.ambient_light_color,
            ),
            (&attributes.sky_light_color, &mut dimension.sky_light_color),
        ] {
            if let Some(raw) = color {
                *field = Some(i32::from_str_radix(
                    raw.strip_prefix('#')
                        .filter(|color| color.len() == 6)
                        .ok_or("se requiere un color RGB hexadecimal")?,
                    16,
                )?);
            }
        }
        if let Some(factor) = attributes.sky_light_factor {
            if !(0.0..=1.0).contains(&factor) {
                return Err("sky_light_factor fuera del rango de dimensión".into());
            }
            dimension.sky_light_factor = Some(factor);
        }
        if let Some(level) = attributes.sky_light_level {
            if !(0.0..=15.0).contains(&level) {
                return Err("sky_light_level fuera del rango de dimensión".into());
            }
            dimension.sky_light_level = Some(level);
        }
        if let Some(anchor) = attributes.respawn_anchor_works {
            dimension.respawn_anchor_works = anchor;
        }
        if let Some(spawns_piglin) = attributes.nether_portal_spawns_piglin {
            dimension.nether_portal_spawns_piglin = spawns_piglin;
        }
        if let Some(rule) = &attributes.bed_rule {
            dimension.bed_rule = compile_bed_rule(rule)?;
        }
        dimension.straw_bed_rule = attributes
            .straw_bed_rule
            .as_ref()
            .map(compile_bed_rule)
            .transpose()?;
        tag.put(
            "attributes",
            json_to_nbt_tag(&serde_json::to_value(attributes)?),
        );
    }
    Ok(())
}

pub(super) fn compile_bed_rule(rule: &DimensionBedRule) -> Result<BedRule> {
    let option = |choice| match choice {
        BedRuleChoice::Always => BedRuleOption::Always,
        BedRuleChoice::WhenDark => BedRuleOption::WhenDark,
        BedRuleChoice::Never => BedRuleOption::Never,
    };
    Ok(BedRule {
        can_sleep: option(rule.can_sleep),
        can_set_spawn: option(rule.can_set_spawn),
        destroy_on_use: rule.destroy_on_use.or(rule.explodes).unwrap_or_default(),
        destroy_on_leave: rule.destroy_on_leave.unwrap_or_default(),
        error_message: rule
            .error_message
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?
            .map(|message| &*message.leak()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pumpkin_world::world_info::{WorldGenSettings, data_files};
    use serde_json::json;

    #[test]
    fn noise_can_start_above_the_world_bottom() {
        let generator: Generator = serde_json::from_value(json!({
            "type":"minecraft:noise",
            "settings":"minecraft:end"
        }))
        .unwrap();
        let shape = NoiseSettings::from_name("minecraft:end").unwrap().shape;
        let bottom = i32::from(shape.min_y) - 64;
        let height = i32::from(shape.height);
        assert!(validate_generator(&generator, bottom, height + 64).is_ok());
        assert!(validate_generator(&generator, bottom, height).is_err());
        assert!(validate_generator(&generator, i32::from(shape.min_y) + 16, height).is_err());
    }

    #[test]
    fn keeps_world_identity_separate_from_a_shared_java_type() {
        let custom = ["worlds:first", "worlds:second"]
            .into_iter()
            .map(|name| DimensionDefinition {
                name: name.into(),
                type_name: "minecraft:overworld".into(),
                generator: json!({
                    "type": "minecraft:flat",
                    "settings": {
                        "layers": [{"block": "minecraft:stone", "height": 1}],
                        "biome": "minecraft:plains", "structure_overrides": []
                    }
                }),
                properties: None,
            })
            .collect();
        let loaded = load(None, custom, BTreeMap::new(), &BTreeMap::new()).unwrap();
        let [first, second] = loaded.entries.as_slice() else {
            panic!("expected both dimensions")
        };
        assert_ne!(first.dimension, second.dimension);
        for entry in [first, second] {
            assert_ne!(entry.dimension, Dimension::OVERWORLD);
            assert_eq!(
                entry.dimension.java_type_id,
                Dimension::OVERWORLD.java_type_id
            );
            assert_eq!(entry.dimension.min_y, Dimension::OVERWORLD.min_y);
            assert_eq!(entry.generator.dimension_type, "minecraft:overworld");
            assert!(entry.registry_entry.is_none());
            assert!(loaded.saved.contains_key(entry.dimension.minecraft_name));
        }
    }

    #[test]
    fn loads_two_worlds_with_one_custom_java_type() {
        let load_with_height = |height| {
            let definitions = [("worlds:north", "stone"), ("worlds:shared", "granite")]
                .into_iter()
                .map(|(name, block)| DimensionDefinition {
                    name: name.into(),
                    type_name: "worlds:shared".into(),
                    generator: json!({
                        "type": "minecraft:flat",
                        "settings": {
                            "biome": "minecraft:plains",
                            "layers": [{"block": format!("minecraft:{block}"), "height": 1}]
                        }
                    }),
                    properties: (name == "worlds:north").then(|| {
                        serde_json::from_value(json!({
                            "min_y": 0, "height": height, "logical_height": height,
                            "coordinate_scale": 1.0, "has_skylight": true, "has_ceiling": false,
                            "ambient_light": 0.0, "infiniburn": "#minecraft:infiniburn_overworld",
                            "monster_spawn_light_level": 0, "monster_spawn_block_light_limit": 0
                        }))
                        .unwrap()
                    }),
                })
                .collect();
            load(None, definitions, BTreeMap::new(), &BTreeMap::new()).unwrap()
        };
        let loaded = load_with_height(128);
        let [north, south] = loaded.entries.as_slice() else {
            panic!("expected both worlds");
        };
        assert_ne!(north.dimension.id, south.dimension.id);
        assert_eq!(south.dimension.minecraft_name, "worlds:shared");
        assert_eq!(north.dimension.java_type_id, south.dimension.java_type_id);
        assert_eq!(south.dimension.height, 128);
        assert_eq!(
            north.registry_entry.as_ref().unwrap().entry_id,
            "worlds:shared"
        );
        assert!(south.registry_entry.is_none());
        assert_ne!(north.generator, south.generator);
        assert_ne!(
            loaded.saved["worlds:shared"],
            load_with_height(144).saved["worlds:shared"]
        );
    }

    #[test]
    fn replaces_the_end_type_without_allocating_a_new_id() {
        let definition = DimensionDefinition {
            name: "minecraft:the_end".into(),
            type_name: "minecraft:the_end".into(),
            generator: json!({
                "type": "minecraft:noise",
                "settings": "minecraft:end",
                "biome_source": {"type": "minecraft:fixed", "biome": "minecraft:the_void"}
            }),
            properties: Some(serde_json::from_value(json!({
                "min_y": 0, "height": 384, "logical_height": 384, "coordinate_scale": 1.0,
                "has_skylight": true, "has_ceiling": false, "ambient_light": 0.1,
                "has_ender_dragon_fight": true, "has_fixed_time": true,
                "infiniburn": "#minecraft:infiniburn_end", "monster_spawn_light_level": 15,
                "monster_spawn_block_light_limit": 0, "skybox": "end",
                "default_clock": "minecraft:the_end", "timelines": "#minecraft:in_end",
                "attributes": {
                    "minecraft:visual/fog_color": "#121316",
                    "minecraft:gameplay/sky_light_level": 0,
                    "minecraft:gameplay/bed_rule": {"can_sleep": "never", "can_set_spawn": "never", "explodes": true}
                }
            })).unwrap()),
        };
        let loaded = load(None, vec![definition], BTreeMap::new(), &BTreeMap::new()).unwrap();
        let [end] = loaded.entries.as_slice() else {
            panic!("expected one replacement")
        };
        assert_eq!(end.dimension.id, Dimension::THE_END.id);
        assert_eq!(end.dimension.height, 384);
        assert_eq!(end.dimension.fog_color, Some(0x121316));
        assert_eq!(end.dimension.sky_light_level, Some(0.0));
        assert!(end.dimension.has_fixed_time && end.dimension.bed_rule.destroy_on_use);
        assert_eq!(end.dimension.timelines, Some("#minecraft:in_end"));
        assert_eq!(
            end.registry_entry.as_ref().unwrap().entry_id,
            "minecraft:the_end"
        );
    }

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

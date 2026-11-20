use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use pumpkin_core::data::datapack::dynamic_registry_loader::json_to_registry_nbt_bytes;
use pumpkin_data::environment_attribute::{EnvironmentAttribute, EnvironmentAttributeType};
use pumpkin_data::registry::{REGISTRY_V_26_3, RegistryEntryData};
use pumpkin_data::tag::{RegistryKey, get_tag_ids};
use pumpkin_hybrid_compat::{
    Result,
    worldgen::{DimensionDefinition, TagDefinition},
};
use pumpkin_util::identifier::Identifier;
use serde_json::{Map, Value};

type Resources = BTreeMap<String, (PathBuf, Value)>;
type RegistryEntries = HashMap<String, HashMap<String, RegistryEntryData>>;
type Tags = BTreeMap<String, Vec<String>>;

#[derive(Default)]
pub(super) struct TimeResources {
    clocks: Resources,
    timelines: Resources,
    tags: Vec<(PathBuf, Vec<TagDefinition>)>,
}

fn add(
    target: &mut Resources,
    jar: &Path,
    kind: &str,
    definitions: BTreeMap<String, Value>,
) -> Result<()> {
    for (id, value) in definitions {
        if let Some((previous, _)) = target.get(&id) {
            return Err(format!(
                "{}: {kind} {id} ya se declara en {}",
                jar.display(),
                previous.display()
            )
            .into());
        }
        target.insert(id, (jar.to_owned(), value));
    }
    Ok(())
}

fn with_vanilla(kind: &str, resources: &Resources) -> Vec<String> {
    REGISTRY_V_26_3
        .iter()
        .filter(|registry| registry.registry_id == kind)
        .flat_map(|registry| registry.entries)
        .map(|entry| format!("minecraft:{}", entry.name))
        .chain(resources.keys().cloned())
        .collect()
}

fn contains(names: &[String], id: &str) -> bool {
    let bare = id.strip_prefix("minecraft:").unwrap_or(id);
    names
        .iter()
        .any(|name| name.strip_prefix("minecraft:").unwrap_or(name) == bare)
}

fn track_value(kind: EnvironmentAttributeType, modifier: &str, value: &Value) -> bool {
    use EnvironmentAttributeType::{AngleDegrees, ArgbColor, Boolean, Float, RgbColor};
    match (kind, modifier) {
        (Float, "override" | "add" | "subtract" | "multiply" | "minimum" | "maximum")
        | (AngleDegrees, "override") => value.as_f64().is_some_and(|n| (n as f32).is_finite()),
        (RgbColor | ArgbColor, "override" | "multiply") => {
            let length = if kind == RgbColor { 6 } else { 8 };
            value
                .as_str()
                .and_then(|text| text.strip_prefix('#'))
                .is_some_and(|hex| {
                    hex.len() == length && hex.bytes().all(|c| c.is_ascii_hexdigit())
                })
        }
        (Boolean, "override") => value.is_boolean(),
        _ => false,
    }
}

fn valid_easing(value: &Value) -> bool {
    if let Some(name) = value.as_str() {
        return matches!(name, "linear" | "constant")
            || ["in_", "in_out_", "out_"].iter().any(|prefix| {
                name.strip_prefix(prefix).is_some_and(|curve| {
                    matches!(
                        curve,
                        "back"
                            | "bounce"
                            | "circ"
                            | "cubic"
                            | "elastic"
                            | "expo"
                            | "quad"
                            | "quart"
                            | "quint"
                            | "sine"
                    )
                })
            });
    }
    value
        .get("cubic_bezier")
        .and_then(Value::as_array)
        .is_some_and(|points| {
            points.len() == 4
                && points
                    .iter()
                    .all(|point| point.as_f64().is_some_and(|n| (n as f32).is_finite()))
                && [0, 2]
                    .iter()
                    .all(|&i| points[i].as_f64().is_some_and(|n| (0.0..=1.0).contains(&n)))
        })
}

fn compile_timeline(value: &mut Value, clocks: &[String]) -> Result<()> {
    let fields = value.as_object_mut().ok_or("se requiere un objeto")?;
    let clock = fields
        .get("clock")
        .and_then(Value::as_str)
        .ok_or("reloj requerido")?;
    if !contains(clocks, clock) {
        return Err(format!("reloj desconocido {clock}").into());
    }
    let period = fields
        .get("period_ticks")
        .map(|period| {
            period
                .as_i64()
                .and_then(|value| i32::try_from(value).ok())
                .filter(|value| *value > 0)
                .ok_or("period_ticks debe ser un entero positivo")
        })
        .transpose()?;
    let valid_tick = |value: &Value| {
        value
            .as_i64()
            .and_then(|tick| i32::try_from(tick).ok())
            .filter(|&tick| tick >= 0 && period.is_none_or(|period| tick <= period))
    };
    if let Some(markers) = fields.get("time_markers") {
        for (name, marker) in markers
            .as_object()
            .ok_or("time_markers debe ser un objeto")?
        {
            if Identifier::parse(name).is_err() {
                return Err(format!("marcador {name:?}: identificador inválido").into());
            }
            let tick = if marker.is_object() {
                if marker
                    .get("show_in_commands")
                    .is_some_and(|flag| !flag.is_boolean())
                {
                    return Err(
                        format!("marcador {name}: show_in_commands debe ser booleano").into(),
                    );
                }
                marker.get("ticks")
            } else {
                Some(marker)
            };
            if tick
                .and_then(valid_tick)
                .is_none_or(|tick| period.is_some_and(|period| tick >= period))
            {
                return Err(format!("marcador {name}: tick inválido").into());
            }
        }
    }
    let Some(tracks) = fields.get_mut("tracks") else {
        return Ok(());
    };
    let tracks = tracks.as_object_mut().ok_or("tracks debe ser un objeto")?;
    let mut synced = Map::new();
    for (name, track) in std::mem::take(tracks) {
        let attribute = EnvironmentAttribute::from_name(&name)
            .ok_or_else(|| format!("atributo desconocido {name}"))?;
        if !attribute.is_syncable() {
            continue;
        }
        if track.get("ease").is_some_and(|ease| !valid_easing(ease)) {
            return Err(format!("{name}: interpolación fuera del contrato").into());
        }
        let modifier = match track.get("modifier") {
            Some(value) => value.as_str().ok_or("modifier debe ser texto")?,
            None => "override",
        };
        let frames = track
            .get("keyframes")
            .and_then(Value::as_array)
            .filter(|frames| !frames.is_empty())
            .ok_or_else(|| format!("{name}: se requieren keyframes"))?;
        let mut previous = 0;
        for frame in frames {
            let tick = frame
                .get("ticks")
                .and_then(valid_tick)
                .filter(|&value| value >= previous)
                .ok_or_else(|| format!("{name}: tick fuera de orden o de rango"))?;
            if !frame
                .get("value")
                .is_some_and(|value| track_value(attribute.attribute_type(), modifier, value))
            {
                return Err(
                    format!("{name}: valor o modificador de keyframe fuera del contrato").into(),
                );
            }
            previous = tick;
        }
        synced.insert(name, track);
    }
    *tracks = synced;
    Ok(())
}

impl TimeResources {
    pub(super) fn add(
        &mut self,
        jar: &Path,
        clocks: BTreeMap<String, Value>,
        timelines: BTreeMap<String, Value>,
        tags: Vec<TagDefinition>,
    ) -> Result<()> {
        add(&mut self.clocks, jar, "world_clock", clocks)?;
        add(&mut self.timelines, jar, "timeline", timelines)?;
        if !tags.is_empty() {
            self.tags.push((jar.to_owned(), tags));
        }
        Ok(())
    }

    pub(super) fn compile(
        mut self,
        dimensions: &[DimensionDefinition],
    ) -> Result<(RegistryEntries, Tags)> {
        let clocks = with_vanilla("world_clock", &self.clocks);
        let timelines = with_vanilla("timeline", &self.timelines);
        let tags = super::registry_tags::resolve_timelines(&self.tags, &timelines)?;
        for (id, (jar, value)) in &self.clocks {
            if !value.as_object().is_some_and(Map::is_empty) {
                return Err(format!(
                    "{}: world_clock {id}: se requiere un objeto vacío",
                    jar.display()
                )
                .into());
            }
        }
        for (id, (jar, value)) in &mut self.timelines {
            compile_timeline(value, &clocks)
                .map_err(|error| format!("{}: timeline {id}: {error}", jar.display()))?;
        }
        for entry in dimensions {
            let Some(properties) = &entry.properties else {
                continue;
            };
            if let Some(clock) = &properties.default_clock
                && !contains(&clocks, clock)
            {
                return Err(format!("{}: reloj desconocido {clock}", entry.name).into());
            }
            if let Some(selector) = properties.timelines.as_deref() {
                let valid = if let Some(tag) = selector.strip_prefix('#') {
                    let qualified = if tag.contains(':') {
                        tag.to_owned()
                    } else {
                        format!("minecraft:{tag}")
                    };
                    tags.contains_key(&qualified)
                        || get_tag_ids(RegistryKey::Timeline, &qualified).is_some()
                } else {
                    contains(&timelines, selector)
                };
                if !valid {
                    return Err(
                        format!("{}: línea temporal desconocida {selector}", entry.name).into(),
                    );
                }
            }
        }
        let mut registries = RegistryEntries::new();
        for (kind, definitions) in [("world_clock", self.clocks), ("timeline", self.timelines)] {
            if !definitions.is_empty() {
                registries.insert(
                    format!("minecraft:{kind}"),
                    definitions
                        .into_iter()
                        .map(|(id, (_, value))| {
                            let entry = RegistryEntryData {
                                entry_id: id.clone(),
                                data: Some(json_to_registry_nbt_bytes(&value)),
                            };
                            (id, entry)
                        })
                        .collect(),
                );
            }
        }
        Ok((registries, tags))
    }
}

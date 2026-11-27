use super::{
    material::{CompiledMaterial, MaterialBlock, MaterialRegistry},
    tags::valid_resource_id,
};
use crate::{Result, checksum::digest};
use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

mod vanilla_veins;

pub(super) fn resource_id(id: &str) -> Result<String> {
    if !valid_resource_id(id) {
        return Err(format!("identificador de generación inválido {id:?}").into());
    }
    Ok(if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    })
}

#[derive(Default)]
pub struct NoiseRegistry {
    pub settings: BTreeMap<String, NoiseSettings>,
    pub functions: BTreeMap<String, Value>,
    pub parameters: BTreeMap<String, NoiseParameters>,
    pub materials: MaterialRegistry,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NoiseParameters {
    pub base_octave: i32,
    #[serde(default = "one")]
    pub base_amplitude: f64,
    #[serde(default = "one_octave")]
    pub octave_count: u8,
    #[serde(default)]
    pub amplitude_modifiers: Vec<f64>,
    #[serde(default)]
    pub normalize: NoiseNormalization,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(untagged)]
pub enum NoiseNormalization {
    Enabled(bool),
    Mode(NoiseNormalizationMode),
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NoiseNormalizationMode {
    Legacy,
}

impl Default for NoiseNormalization {
    fn default() -> Self {
        Self::Enabled(true)
    }
}

fn one() -> f64 {
    1.0
}

fn one_octave() -> u8 {
    1
}

impl NoiseParameters {
    pub(super) fn validate(&self) -> Result<()> {
        if !(-32..=32).contains(&self.base_octave)
            || !(1..=32).contains(&self.octave_count)
            || !(f64::from(1.0e-5_f32)..=1_000_000.0).contains(&self.base_amplitude)
            || (!self.amplitude_modifiers.is_empty()
                && self.amplitude_modifiers.len() != usize::from(self.octave_count))
            || self
                .amplitude_modifiers
                .iter()
                .any(|value| !(-1_000_000.0..=1_000_000.0).contains(value))
        {
            return Err("parámetros de octavas fuera del contrato de ruido".into());
        }
        Ok(())
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NoiseSettings {
    pub sea_level: i32,
    #[serde(serialize_with = "serialize_noise_block")]
    pub default_block: MaterialBlock,
    #[serde(serialize_with = "serialize_noise_block")]
    pub default_fluid: MaterialBlock,
    pub noise: NoiseShape,
    pub material_rule: Value,
    pub noise_router: NoiseRouter,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    aquifers: Option<AquiferDefinition>,
    pub spawn_target: Vec<BTreeMap<String, SpawnRange>>,
    // The debug screen samples these separately from the terrain router.
    #[serde(default, rename = "debug_functions", skip_serializing)]
    _debug_functions: Vec<DebugFunction>,
    #[serde(default)]
    pub legacy_random_source: bool,
    #[serde(default)]
    pub disable_mob_generation: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DebugFunction {
    #[serde(rename = "label")]
    _label: String,
    #[serde(rename = "function")]
    _function: serde::de::IgnoredAny,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct AquiferDefinition {
    barrier: Value,
    fluid_level_floodedness: Value,
    fluid_level_spread: Value,
    lava: Value,
    exclusion: Value,
    surface_level: Value,
}

fn serialize_noise_block<S: Serializer>(
    block: &MaterialBlock,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    // Preserve the fingerprints of existing worlds that use an ID without properties.
    if let MaterialBlock::State { id, properties } = block
        && properties.is_empty()
    {
        return BTreeMap::from([("id", id)]).serialize(serializer);
    }
    block.serialize(serializer)
}

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
pub enum SpawnRange {
    Point(f64),
    Interval([f64; 2]),
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NoiseShape {
    pub min_y: i8,
    pub height: u16,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NoiseRouter {
    pub final_density: Value,
    pub chunk_surface_level: Value,
    pub temperature: Value,
    pub vegetation: Value,
    pub continents: Value,
    pub erosion: Value,
    pub depth: Value,
    pub ridges: Value,
}

pub fn is_builtin_noise_settings(name: &str) -> bool {
    matches!(
        name.strip_prefix("minecraft:").unwrap_or(name),
        "overworld" | "amplified" | "large_biomes" | "nether" | "end"
    )
}

impl NoiseRegistry {
    pub fn validate_dimensions<'a>(
        &self,
        dimensions: impl IntoIterator<Item = (&'a str, Option<&'a str>)>,
    ) -> Result<()> {
        let mut replacements = BTreeSet::new();
        let mut declared = BTreeSet::new();
        for (dimension, settings) in dimensions {
            declared.insert(dimension);
            let Some(settings) = settings else {
                continue;
            };
            let id = resource_id(settings)?;
            if !self.settings.contains_key(&id) && !is_builtin_noise_settings(&id) {
                return Err(format!("{dimension}: ajustes de ruido desconocidos {id}").into());
            }
            if let Some(definition) = self.settings.get(&id) {
                if dimension == "minecraft:overworld" && !definition.spawn_target.is_empty() {
                    return Err(format!(
                        "{dimension}: {id} usa spawn_target en la búsqueda del punto de aparición"
                    )
                    .into());
                }
                if vanilla_dimension_for_settings(&id) == Some(dimension) {
                    replacements.insert(id);
                }
            }
        }
        for (id, settings) in &self.settings {
            if let Some(dimension) = vanilla_dimension_for_settings(id)
                && !replacements.contains(id)
            {
                if matches!(
                    id.as_str(),
                    "minecraft:overworld" | "minecraft:nether" | "minecraft:end"
                ) && !declared.contains(dimension)
                {
                    if dimension == "minecraft:overworld" && !settings.spawn_target.is_empty() {
                        return Err(format!(
                            "{dimension}: {id} usa spawn_target en la búsqueda del punto de aparición"
                        )
                        .into());
                    }
                    continue;
                }
                return Err(format!(
                    "{id}: se requiere una definición explícita de {dimension} que seleccione estos ajustes"
                ).into());
            }
        }
        Ok(())
    }

    pub fn validate(&self) -> Result<()> {
        for (id, settings) in &self.settings {
            settings
                .compile(self)
                .map_err(|error| format!("{id}: {error}"))?;
        }
        let mut library = DensityCompiler::new(self);
        for id in self.functions.keys() {
            library.reference(id, 0)?;
        }
        for (id, parameters) in &self.parameters {
            parameters
                .validate()
                .map_err(|error| format!("{id}: {error}"))?;
        }
        self.materials.validate(&self.parameters)
    }

    /// A mod that overrides vanilla overworld density functions without the overworld's noise
    /// settings, as Flat Savanna's `offset`, changes the vanilla overworld all the same: the
    /// overworld then compiles from vanilla's settings with the overrides. The spawn search
    /// stays the engine's vanilla one, so no override may reach its climate functions.
    pub fn with_vanilla_overworld(&mut self) -> Result<()> {
        const OVERWORLD: &str = "minecraft:overworld";
        if self.settings.contains_key(OVERWORLD)
            || !self
                .functions
                .keys()
                .any(|id| id.starts_with("minecraft:overworld/"))
        {
            return Ok(());
        }
        let mut settings: NoiseSettings = serde_json::from_str(include_str!(
            "density/vanilla_overworld/noise_settings.json"
        ))?;
        for target in std::mem::take(&mut settings.spawn_target) {
            for id in target.keys() {
                let mut climate = DensityCompiler::new(self);
                climate.reference(id, 0)?;
                if let Some(changed) = climate
                    .resolved
                    .keys()
                    .find(|resolved| self.functions.contains_key(*resolved))
                {
                    return Err(format!(
                        "{changed} cambia {id}, que la búsqueda del punto de aparición usa"
                    )
                    .into());
                }
            }
        }
        self.settings.insert(OVERWORLD.to_owned(), settings);
        Ok(())
    }

    pub fn extend(&mut self, other: Self) -> Result<()> {
        for (id, settings) in other.settings {
            if self.settings.insert(id.clone(), settings).is_some() {
                return Err(format!("ajustes de ruido duplicados {id}").into());
            }
        }
        for (id, function) in other.functions {
            if self.functions.insert(id.clone(), function).is_some() {
                return Err(format!("función de densidad duplicada {id}").into());
            }
        }
        for (id, parameters) in other.parameters {
            if self.parameters.insert(id.clone(), parameters).is_some() {
                return Err(format!("parámetros de ruido duplicados {id}").into());
            }
        }
        self.materials.extend(other.materials)
    }
}

fn vanilla_dimension_for_settings(settings: &str) -> Option<&'static str> {
    match settings {
        "minecraft:overworld" | "minecraft:amplified" | "minecraft:large_biomes" => {
            Some("minecraft:overworld")
        }
        "minecraft:nether" => Some("minecraft:the_nether"),
        "minecraft:end" => Some("minecraft:the_end"),
        _ => None,
    }
}

impl NoiseSettings {
    pub fn compile(&self, registry: &NoiseRegistry) -> Result<CompiledNoiseRouter> {
        let shape = &self.noise;
        // shortcut: the engine stores the noise min_y as i8, so it stops at -128 instead of
        // vanilla's -2032; widen GenerationShapeConfig when a mod needs a deeper floor.
        if shape.min_y % 16 != 0
            || !(16..=4064).contains(&shape.height)
            || !shape.height.is_multiple_of(16)
            || i32::from(shape.min_y) + i32::from(shape.height) <= 0
            || i32::from(shape.min_y) + i32::from(shape.height) > 2032
        {
            return Err("rango vertical de los ajustes de ruido fuera del contrato".into());
        }
        if self.disable_mob_generation {
            return Err("disable_mob_generation: true fuera del contrato".into());
        }
        for id in [self.default_block.name(), self.default_fluid.name()] {
            resource_id(id)?;
        }
        for target in &self.spawn_target {
            for (name, range) in target {
                let id = resource_id(name)?;
                if !id.starts_with("minecraft:") && !registry.functions.contains_key(&id) {
                    return Err(
                        format!("spawn_target: función de densidad desconocida {id}").into(),
                    );
                }
                let [min, max] = match *range {
                    SpawnRange::Point(value) => [value, value],
                    SpawnRange::Interval(bounds) => bounds,
                };
                if !min.is_finite() || !max.is_finite() || min > max {
                    return Err(format!("spawn_target: intervalo inválido para {id}").into());
                }
            }
        }
        let router = &self.noise_router;
        let mut terrain = DensityCompiler::new(registry);
        let erosion = terrain.compile(&router.erosion, 0)?;
        let depth = terrain.compile(&router.depth, 0)?;
        let final_density = terrain.compile(&router.final_density, 0)?;
        let mut surface = DensityCompiler::new(registry);
        surface.compile(&router.chunk_surface_level, 0)?;
        let mut aquifer_surface = DensityCompiler::new(registry);
        let aquifer = self
            .aquifers
            .as_ref()
            .map(|definition| -> Result<_> {
                if definition.surface_level != router.chunk_surface_level {
                    aquifer_surface.compile(&definition.surface_level, 0)?;
                }
                Ok(CompiledAquifer {
                    barrier: terrain.compile(&definition.barrier, 0)?,
                    floodedness: terrain.compile(&definition.fluid_level_floodedness, 0)?,
                    spread: terrain.compile(&definition.fluid_level_spread, 0)?,
                    lava: terrain.compile(&definition.lava, 0)?,
                    exclusion: terrain.compile(&definition.exclusion, 0)?,
                    surface: (!aquifer_surface.nodes.is_empty())
                        .then(|| std::mem::take(&mut aquifer_surface.nodes)),
                })
            })
            .transpose()?;
        let mut climate = DensityCompiler::new(registry);
        let climate_outputs = [
            climate.compile(&router.temperature, 0)?,
            climate.compile(&router.vegetation, 0)?,
            climate.compile(&router.continents, 0)?,
            climate.compile(&router.erosion, 0)?,
            climate.compile(&router.depth, 0)?,
            climate.compile(&router.ridges, 0)?,
        ];
        let (material, material_parameters) = registry
            .materials
            .compile(&self.material_rule, &registry.parameters)?;
        let mut material_density = DensityCompiler::new(registry);
        let compiled_material =
            material.map_densities(&mut |source| material_density.compile(source, 0))?;
        let dependencies = [
            &terrain.resolved,
            &surface.resolved,
            &climate.resolved,
            &aquifer_surface.resolved,
            &material_density.resolved,
        ]
        .into_iter()
        .flat_map(BTreeMap::keys)
        .filter_map(|id| registry.functions.get(id).map(|function| (id, function)))
        .collect::<BTreeMap<_, _>>();
        let parameters = [
            &terrain.parameters,
            &surface.parameters,
            &climate.parameters,
            &aquifer_surface.parameters,
            &material_density.parameters,
        ]
        .into_iter()
        .flatten()
        .chain(&material_parameters)
        .map(|id| (id, &registry.parameters[id]))
        .collect::<BTreeMap<_, _>>();
        let bytes = match &material {
            CompiledMaterial::Custom(rule) => {
                serde_json::to_vec(&(self, dependencies, parameters, rule))?
            }
            CompiledMaterial::Builtin(_) if parameters.is_empty() => {
                serde_json::to_vec(&(self, dependencies))?
            }
            CompiledMaterial::Builtin(_) => serde_json::to_vec(&(self, dependencies, parameters))?,
        };
        let fingerprint = digest(bytes.as_slice())?;
        Ok(CompiledNoiseRouter {
            fingerprint,
            material: compiled_material,
            material_density: material_density.nodes,
            terrain: terrain.nodes,
            erosion,
            depth,
            final_density,
            surface: surface.nodes,
            climate: climate.nodes,
            climate_outputs,
            aquifer,
        })
    }
}

pub struct CompiledNoiseRouter {
    pub fingerprint: String,
    pub material: CompiledMaterial<usize>,
    pub material_density: Vec<DensityNode>,
    pub terrain: Vec<DensityNode>,
    pub erosion: usize,
    pub depth: usize,
    pub final_density: usize,
    pub surface: Vec<DensityNode>,
    pub climate: Vec<DensityNode>,
    pub climate_outputs: [usize; 6],
    pub aquifer: Option<CompiledAquifer>,
}

pub struct CompiledAquifer {
    pub barrier: usize,
    pub floodedness: usize,
    pub spread: usize,
    pub lava: usize,
    pub exclusion: usize,
    pub surface: Option<Vec<DensityNode>>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    X,
    Y,
    Z,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tiling {
    #[default]
    ClampToEdge,
    Repeat,
    MirroredRepeat,
}

#[derive(Clone, Copy)]
pub enum Binary {
    Add,
    Mul,
    Min,
    Max,
    Sub,
    Div,
}

#[derive(Clone, Copy)]
pub enum Unary {
    Abs,
    Negate,
    Square,
    Cube,
    HalfNegative,
    QuarterNegative,
    Squeeze,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gradient {
    pub axis: Axis,
    #[serde(default)]
    pub tiling: Tiling,
    pub from_coordinate: i32,
    pub to_coordinate: i32,
    pub from_value: f32,
    pub to_value: f32,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DistanceMetric {
    #[default]
    Euclidean,
    EuclideanSquared,
    Manhattan,
    Chebyshev,
}

pub struct Spline {
    pub coordinate: usize,
    pub points: Vec<SplinePoint>,
}

pub struct SplinePoint {
    pub location: f32,
    pub derivative: f32,
    pub value: SplineValue,
}

pub enum SplineValue {
    Fixed(f32),
    Curve(Spline),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OldBlendedNoise {
    pub xz_scale: f64,
    pub y_scale: f64,
    pub xz_factor: f64,
    pub y_factor: f64,
    pub smear_scale_multiplier: f64,
}

pub enum DensityNode {
    Constant(f32),
    FindTopSurface {
        density: usize,
        upper_bound: usize,
        lower_bound: i32,
        cell_height: i32,
    },
    Gradient(Gradient),
    Binary(Binary, usize, usize),
    Unary(Unary, usize),
    Clamp {
        input: usize,
        min: f32,
        max: f32,
    },
    Lerp {
        alpha: usize,
        first: usize,
        second: usize,
    },
    RangeChoice {
        input: usize,
        min_inclusive: f32,
        max_exclusive: f32,
        when_in_range: usize,
        when_out_of_range: usize,
    },
    /// `functions[i]` for the first threshold the input is below, the last above them all.
    IntervalSelect {
        input: usize,
        thresholds: Vec<f32>,
        functions: Vec<usize>,
    },
    Slice {
        input: usize,
        axis: Axis,
        coordinate: i32,
    },
    Interpolated {
        input: usize,
        cell_size_xz: i32,
        cell_size_y: i32,
    },
    Noise {
        id: String,
        xz_scale: f64,
        y_scale: f64,
        shifts: Option<[usize; 3]>,
    },
    OldBlendedNoise(OldBlendedNoise),
    Cache(usize),
    Spline(Spline),
    DistanceToPoint {
        point: [i32; 3],
        metric: DistanceMetric,
    },
    ShiftX,
    ShiftZ,
    BlendDensity(usize),
    BlendAlpha,
    BlendOffset,
    Beardifier,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TwoInputs {
    left: Value,
    right: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    input: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SplineInput {
    coordinate: Value,
    points: Vec<SplinePointInput>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SplinePointInput {
    location: f32,
    derivative: f32,
    value: Value,
}

struct DensityCompiler<'a> {
    registry: &'a NoiseRegistry,
    visiting: BTreeSet<String>,
    resolved: BTreeMap<String, usize>,
    parameters: BTreeSet<String>,
    nodes: Vec<DensityNode>,
}

/// Vanilla 26.3 `data/minecraft/worldgen/density_function/*/base_3d_noise.json`.
fn builtin_base_noise(id: &str) -> Option<Value> {
    let (y_factor, y_scale, smear) = match id {
        "minecraft:overworld/base_3d_noise" => (160.0, 0.125, 8.0),
        "minecraft:nether/base_3d_noise" => (60.0, 0.375, 8.0),
        "minecraft:end/base_3d_noise" => (160.0, 0.25, 4.0),
        _ => return None,
    };
    Some(serde_json::json!({
        "type": "minecraft:old_blended_noise", "xz_scale": 0.25, "xz_factor": 80.0,
        "y_scale": y_scale, "y_factor": y_factor, "smear_scale_multiplier": smear,
    }))
}

/// Vanilla 26.3 overworld shaping and cave functions, copied minified from the server datapack.
fn vanilla_overworld(id: &str) -> Option<Value> {
    let source = match id.strip_prefix("minecraft:overworld/")? {
        "offset" => include_str!("density/vanilla_overworld/offset.json"),
        "factor" => include_str!("density/vanilla_overworld/factor.json"),
        "jaggedness" => include_str!("density/vanilla_overworld/jaggedness.json"),
        "depth" => include_str!("density/vanilla_overworld/depth.json"),
        "ridges_folded" => include_str!("density/vanilla_overworld/ridges_folded.json"),
        "sloped_cheese" => include_str!("density/vanilla_overworld/sloped_cheese.json"),
        "preliminary_surface_level" => {
            include_str!("density/vanilla_overworld/preliminary_surface_level.json")
        }
        "chunk_surface_level" => include_str!("density/vanilla_overworld/chunk_surface_level.json"),
        "final_density" => include_str!("density/vanilla_overworld/final_density.json"),
        "caves/entrances" => include_str!("density/vanilla_overworld/caves_entrances.json"),
        "caves/noodle" => include_str!("density/vanilla_overworld/caves_noodle.json"),
        "caves/pillars" => include_str!("density/vanilla_overworld/caves_pillars.json"),
        "caves/spaghetti_2d" => include_str!("density/vanilla_overworld/caves_spaghetti_2d.json"),
        "caves/spaghetti_2d_thickness_modulator" => {
            include_str!("density/vanilla_overworld/caves_spaghetti_2d_thickness_modulator.json")
        }
        "caves/spaghetti_roughness_function" => {
            include_str!("density/vanilla_overworld/caves_spaghetti_roughness_function.json")
        }
        _ => return None,
    };
    Some(serde_json::from_str(source).expect("bundled vanilla density function"))
}

fn builtin_climate_density(id: &str) -> Option<Value> {
    let (noise, cache) = match id {
        "minecraft:overworld/continents" => ("minecraft:continentalness", true),
        "minecraft:overworld/erosion" => ("minecraft:erosion", true),
        "minecraft:overworld/ridges" => ("minecraft:ridge", true),
        "minecraft:overworld/temperature" => ("minecraft:temperature", false),
        "minecraft:overworld/vegetation" => ("minecraft:vegetation", false),
        "minecraft:overworld_large_biomes/continents" => ("minecraft:continentalness_large", true),
        "minecraft:overworld_large_biomes/erosion" => ("minecraft:erosion_large", true),
        "minecraft:overworld_large_biomes/temperature" => ("minecraft:temperature_large", false),
        "minecraft:overworld_large_biomes/vegetation" => ("minecraft:vegetation_large", false),
        _ => return None,
    };
    let density = serde_json::json!({
        "type": "minecraft:noise",
        "noise": noise,
        "shift_x": "minecraft:shift_x",
        "shift_z": "minecraft:shift_z",
        "xz_scale": 0.25,
        "y_scale": 0.0,
    });
    Some(if cache {
        serde_json::json!({"type": "minecraft:cache", "input": density})
    } else {
        density
    })
}

impl<'a> DensityCompiler<'a> {
    fn new(registry: &'a NoiseRegistry) -> Self {
        Self {
            registry,
            visiting: BTreeSet::new(),
            resolved: BTreeMap::new(),
            parameters: BTreeSet::new(),
            nodes: Vec::new(),
        }
    }

    fn reference(&mut self, id: &str, depth: usize) -> Result<usize> {
        let id = resource_id(id)?;
        if let Some(&index) = self.resolved.get(&id) {
            return Ok(index);
        }
        let builtin;
        let expression = match self.registry.functions.get(&id) {
            Some(expression) => Some(expression),
            None => {
                builtin = builtin_climate_density(&id)
                    .or_else(|| builtin_base_noise(&id))
                    .or_else(|| vanilla_overworld(&id))
                    .or_else(|| vanilla_veins::density(&id));
                builtin.as_ref()
            }
        };
        let index = if let Some(expression) = expression {
            if !self.visiting.insert(id.clone()) {
                return Err(format!("ciclo en la función de densidad {id}").into());
            }
            let index = self
                .compile(expression, depth + 1)
                .map_err(|error| format!("{id}: {error}"))?;
            self.visiting.remove(&id);
            index
        } else {
            let node = match id.as_str() {
                "minecraft:y" => DensityNode::Gradient(Gradient {
                    axis: Axis::Y,
                    tiling: Tiling::ClampToEdge,
                    from_coordinate: -4064,
                    to_coordinate: 4062,
                    from_value: -4064.0,
                    to_value: 4062.0,
                }),
                "minecraft:shift_x" => DensityNode::ShiftX,
                "minecraft:shift_z" => DensityNode::ShiftZ,
                _ => return Err(format!("función de densidad desconocida {id}").into()),
            };
            let index = self.nodes.len();
            self.nodes.push(node);
            index
        };
        self.resolved.insert(id, index);
        Ok(index)
    }

    fn compile(&mut self, expression: &Value, depth: usize) -> Result<usize> {
        if depth >= 96 || self.nodes.len() >= 4096 {
            return Err("grafo de funciones de densidad fuera del límite del perfil".into());
        }
        let node = match expression {
            Value::Number(number) => {
                let value = number.as_f64().ok_or("densidad numérica inválida")? as f32;
                if !value.is_finite() {
                    return Err("densidad fuera del rango f32".into());
                }
                DensityNode::Constant(value)
            }
            Value::String(id) => return self.reference(id, depth),
            Value::Object(fields) => {
                let mut fields = fields.clone();
                let kind = fields
                    .remove("type")
                    .ok_or("función de densidad sin type")?;
                let kind = kind.as_str().ok_or("type de densidad inválido")?;
                self.operator(kind, Value::Object(fields), depth + 1)
                    .map_err(|error| format!("{kind}: {error}"))?
            }
            _ => return Err("se requiere un número, referencia u operación de densidad".into()),
        };
        let index = self.nodes.len();
        self.nodes.push(node);
        Ok(index)
    }

    fn operator(&mut self, kind: &str, fields: Value, depth: usize) -> Result<DensityNode> {
        use DensityNode as Node;
        let kind = kind.strip_prefix("minecraft:").unwrap_or(kind);
        let binary = match kind {
            "add" => Some(Binary::Add),
            "sub" => Some(Binary::Sub),
            "mul" => Some(Binary::Mul),
            "min" => Some(Binary::Min),
            "max" => Some(Binary::Max),
            "div" => Some(Binary::Div),
            _ => None,
        };
        if let Some(op) = binary {
            let args: TwoInputs = serde_json::from_value(fields)?;
            return Ok(Node::Binary(
                op,
                self.compile(&args.left, depth)?,
                self.compile(&args.right, depth)?,
            ));
        }
        let unary = match kind {
            "abs" => Some(Unary::Abs),
            "negate" => Some(Unary::Negate),
            "square" => Some(Unary::Square),
            "cube" => Some(Unary::Cube),
            "half_negative" => Some(Unary::HalfNegative),
            "quarter_negative" => Some(Unary::QuarterNegative),
            "squeeze" => Some(Unary::Squeeze),
            _ => None,
        };
        if let Some(op) = unary {
            let args: Input = serde_json::from_value(fields)?;
            return Ok(Node::Unary(op, self.compile(&args.input, depth)?));
        }
        let args = serde_json::from_value::<SpecialOperator>({
            let Value::Object(mut fields) = fields else {
                unreachable!("operator fields come from a JSON object");
            };
            fields.insert("type".into(), Value::String(kind.into()));
            Value::Object(fields)
        })?;
        Ok(match args {
            SpecialOperator::Gradient(gradient) => {
                if gradient.from_coordinate >= gradient.to_coordinate
                    || !(-30_000_000..=30_000_000).contains(&gradient.from_coordinate)
                    || !(-30_000_000..=30_000_000).contains(&gradient.to_coordinate)
                    || !(gradient.to_value - gradient.from_value).is_finite()
                {
                    return Err("rango de gradiente inválido".into());
                }
                Node::Gradient(gradient)
            }
            SpecialOperator::Clamp { input, min, max } => {
                if !min.is_finite() || !max.is_finite() || min > max {
                    return Err("límites de clamp inválidos".into());
                }
                Node::Clamp {
                    input: self.compile(&input, depth)?,
                    min,
                    max,
                }
            }
            SpecialOperator::Lerp {
                alpha,
                first,
                second,
            } => Node::Lerp {
                alpha: self.compile(&alpha, depth)?,
                first: self.compile(&first, depth)?,
                second: self.compile(&second, depth)?,
            },
            SpecialOperator::RangeChoice {
                input,
                min_inclusive,
                max_exclusive,
                when_in_range,
                when_out_of_range,
            } => {
                if !min_inclusive.is_finite()
                    || !max_exclusive.is_finite()
                    || min_inclusive >= max_exclusive
                {
                    return Err("límites de range_choice inválidos".into());
                }
                Node::RangeChoice {
                    input: self.compile(&input, depth)?,
                    min_inclusive,
                    max_exclusive,
                    when_in_range: self.compile(&when_in_range, depth)?,
                    when_out_of_range: self.compile(&when_out_of_range, depth)?,
                }
            }
            SpecialOperator::IntervalSelect {
                input,
                thresholds,
                functions,
            } => {
                // The codec wants ascending thresholds and one function more than thresholds.
                if functions.len() != thresholds.len() + 1
                    || thresholds.iter().any(|threshold| !threshold.is_finite())
                    || thresholds.windows(2).any(|pair| pair[0] >= pair[1])
                {
                    return Err("umbrales de interval_select inválidos".into());
                }
                Node::IntervalSelect {
                    input: self.compile(&input, depth)?,
                    thresholds,
                    functions: functions
                        .iter()
                        .map(|function| self.compile(function, depth))
                        .collect::<Result<_>>()?,
                }
            }
            SpecialOperator::FindTopSurface {
                density,
                upper_bound,
                lower_bound,
                cell_height,
            } => {
                if !(-4064..=4062).contains(&lower_bound) || cell_height < 1 {
                    return Err(
                        "find_top_surface: lower_bound o cell_height fuera del codec".into(),
                    );
                }
                Node::FindTopSurface {
                    density: self.compile(&density, depth)?,
                    upper_bound: self.compile(&upper_bound, depth)?,
                    lower_bound,
                    cell_height,
                }
            }
            SpecialOperator::Slice {
                input,
                axis,
                coordinate,
            } => {
                if !(-30_000_000..=30_000_000).contains(&coordinate) {
                    return Err("coordenada de slice fuera del mundo".into());
                }
                Node::Slice {
                    input: self.compile(&input, depth)?,
                    axis,
                    coordinate,
                }
            }
            SpecialOperator::Interpolated {
                input,
                cell_size_xz,
                cell_size_y,
            } => {
                // shortcut: vanilla takes any positive size; the engine's cells divide 16.
                if !matches!(cell_size_xz, 1 | 2 | 4 | 8 | 16)
                    || !matches!(cell_size_y, 1 | 2 | 4 | 8 | 16)
                {
                    return Err("tamaño de celda fuera del contrato 1, 2, 4, 8 o 16".into());
                }
                Node::Interpolated {
                    input: self.compile(&input, depth)?,
                    cell_size_xz,
                    cell_size_y,
                }
            }
            SpecialOperator::Noise {
                noise,
                xz_scale,
                y_scale,
                shift_x,
                shift_y,
                shift_z,
            } => {
                let id = resource_id(&noise)?;
                if let Some(parameters) = self.registry.parameters.get(&id) {
                    parameters
                        .validate()
                        .map_err(|error| format!("{id}: {error}"))?;
                    self.parameters.insert(id.clone());
                } else if !id.starts_with("minecraft:") {
                    return Err(format!("parámetros de ruido desconocidos {id}").into());
                }
                if !xz_scale.is_finite() || !y_scale.is_finite() {
                    return Err("escala de ruido no finita".into());
                }
                let shifts = if shift_x.is_some() || shift_y.is_some() || shift_z.is_some() {
                    let zero = Value::from(0);
                    Some([
                        self.compile(shift_x.as_ref().unwrap_or(&zero), depth)?,
                        self.compile(shift_y.as_ref().unwrap_or(&zero), depth)?,
                        self.compile(shift_z.as_ref().unwrap_or(&zero), depth)?,
                    ])
                } else {
                    None
                };
                Node::Noise {
                    id,
                    xz_scale,
                    y_scale,
                    shifts,
                }
            }
            SpecialOperator::OldBlendedNoise(noise) => {
                for (field, value) in [
                    ("xz_scale", noise.xz_scale),
                    ("y_scale", noise.y_scale),
                    ("xz_factor", noise.xz_factor),
                    ("y_factor", noise.y_factor),
                ] {
                    if !(0.001..=1000.0).contains(&value) {
                        return Err(format!("{field} fuera de 0.001..=1000").into());
                    }
                }
                if !(1.0..=8.0).contains(&noise.smear_scale_multiplier) {
                    return Err("smear_scale_multiplier fuera de 1..=8".into());
                }
                Node::OldBlendedNoise(noise)
            }
            SpecialOperator::BlendDensity { input } => {
                Node::BlendDensity(self.compile(&input, depth)?)
            }
            SpecialOperator::Cache { input } => Node::Cache(self.compile(&input, depth)?),
            SpecialOperator::Spline { spline } => match self.spline(spline, depth)? {
                SplineValue::Fixed(value) => Node::Constant(value),
                SplineValue::Curve(curve) => Node::Spline(curve),
            },
            SpecialOperator::DistanceToPoint { point, metric } => {
                if point
                    .iter()
                    .any(|coordinate| !(-30_000_000..=30_000_000).contains(coordinate))
                {
                    return Err("punto de referencia fuera del mundo".into());
                }
                Node::DistanceToPoint { point, metric }
            }
            SpecialOperator::BlendAlpha {} => Node::BlendAlpha,
            SpecialOperator::BlendOffset {} => Node::BlendOffset,
            SpecialOperator::Beardifier {} => Node::Beardifier,
        })
    }

    fn spline(&mut self, input: Value, depth: usize) -> Result<SplineValue> {
        if depth >= 96 {
            return Err("anidación de spline fuera del límite del perfil".into());
        }
        if let Some(value) = input.as_f64() {
            let value = value as f32;
            if !value.is_finite() {
                return Err("valor de spline fuera del rango f32".into());
            }
            return Ok(SplineValue::Fixed(value));
        }
        let SplineInput { coordinate, points } = serde_json::from_value(input)?;
        if points.is_empty()
            || points
                .iter()
                .any(|point| !point.location.is_finite() || !point.derivative.is_finite())
        {
            return Err("el spline requiere puntos finitos".into());
        }
        let coordinate = self.compile(&coordinate, depth + 1)?;
        let points = points
            .into_iter()
            .map(|point| {
                Ok(SplinePoint {
                    location: point.location,
                    derivative: point.derivative,
                    value: self.spline(point.value, depth + 1)?,
                })
            })
            .collect::<Result<_>>()?;
        Ok(SplineValue::Curve(Spline { coordinate, points }))
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum SpecialOperator {
    Gradient(Gradient),
    Clamp {
        input: Value,
        min: f32,
        max: f32,
    },
    Lerp {
        alpha: Value,
        first: Value,
        second: Value,
    },
    RangeChoice {
        input: Value,
        min_inclusive: f32,
        max_exclusive: f32,
        when_in_range: Value,
        when_out_of_range: Value,
    },
    IntervalSelect {
        input: Value,
        thresholds: Vec<f32>,
        functions: Vec<Value>,
    },
    Slice {
        input: Value,
        axis: Axis,
        coordinate: i32,
    },
    FindTopSurface {
        density: Value,
        upper_bound: Value,
        lower_bound: i32,
        cell_height: i32,
    },
    Interpolated {
        input: Value,
        cell_size_xz: i32,
        cell_size_y: i32,
    },
    Noise {
        noise: String,
        xz_scale: f64,
        y_scale: f64,
        shift_x: Option<Value>,
        shift_y: Option<Value>,
        shift_z: Option<Value>,
    },
    OldBlendedNoise(OldBlendedNoise),
    BlendDensity {
        input: Value,
    },
    Cache {
        input: Value,
    },
    Spline {
        spline: Value,
    },
    DistanceToPoint {
        point: [i32; 3],
        #[serde(default)]
        metric: DistanceMetric,
    },
    BlendAlpha {},
    BlendOffset {},
    Beardifier {},
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fingerprints_the_density_graph_used_by_ore_vein_rules() {
        let settings: NoiseSettings = serde_json::from_value(json!({
            "sea_level":0, "default_block":"minecraft:stone", "default_fluid":"minecraft:air",
            "noise":{"min_y":0,"height":128},
            "material_rule":{"type":"minecraft:ore_vein","ore_block":"minecraft:copper_ore",
                "raw_ore_block":"minecraft:raw_copper_block","filler_block":"minecraft:granite",
                "raw_ore_chance":0.02,"density":"example:ore_density","richness":0.5,
                "filler_gap":-1.0},
            "noise_router":{"final_density":0,"chunk_surface_level":0,"temperature":0,
                "vegetation":0,"continents":0,"erosion":0,"depth":0,"ridges":0},
            "spawn_target":[]
        }))
        .unwrap();
        let mut registry = NoiseRegistry::default();
        registry
            .functions
            .insert("example:ore_density".into(), json!(1.0));
        let initial = settings.compile(&registry).unwrap().fingerprint;
        registry
            .functions
            .insert("example:ore_density".into(), json!(0.0));
        assert_ne!(settings.compile(&registry).unwrap().fingerprint, initial);
        registry.functions.clear();
        let error = settings.compile(&registry).err().unwrap();
        assert!(error.to_string().contains("example:ore_density"));
    }

    #[test]
    fn resolves_vanilla_climate_functions_without_a_datapack_override() {
        let registry = NoiseRegistry::default();
        let mut compiler = DensityCompiler::new(&registry);
        let index = compiler
            .reference("minecraft:overworld/continents", 0)
            .unwrap();
        let DensityNode::Cache(noise) = compiler.nodes[index] else {
            panic!("continentalness should retain the vanilla cache");
        };
        let DensityNode::Noise {
            ref id,
            xz_scale,
            y_scale,
            shifts: Some([x, y, z]),
        } = compiler.nodes[noise]
        else {
            panic!("continentalness should use shifted noise");
        };
        assert_eq!(id, "minecraft:continentalness");
        assert_eq!((xz_scale, y_scale), (0.25, 0.0));
        assert!(matches!(compiler.nodes[x], DensityNode::ShiftX));
        assert!(matches!(compiler.nodes[y], DensityNode::Constant(0.0)));
        assert!(matches!(compiler.nodes[z], DensityNode::ShiftZ));
        assert_eq!(
            compiler.reference("overworld/continents", 0).unwrap(),
            index
        );
    }

    #[test]
    fn overriding_a_vanilla_overworld_function_compiles_the_vanilla_overworld() {
        let mut registry = NoiseRegistry::default();
        registry.with_vanilla_overworld().unwrap();
        assert!(
            registry.settings.is_empty(),
            "nothing overridden, nothing added"
        );
        registry
            .functions
            .insert("minecraft:overworld/offset".into(), json!(-0.4));
        registry.with_vanilla_overworld().unwrap();
        let settings = &registry.settings["minecraft:overworld"];
        assert!(settings.spawn_target.is_empty());
        // The whole vanilla router compiles, caves and their interval_select included.
        settings.compile(&registry).unwrap();
        registry.validate_dimensions([]).unwrap();

        let mut climate = NoiseRegistry::default();
        climate
            .functions
            .insert("minecraft:overworld/erosion".into(), json!(0.0));
        let error = climate.with_vanilla_overworld().unwrap_err().to_string();
        assert!(error.contains("búsqueda del punto de aparición"), "{error}");
    }

    #[test]
    fn interval_select_wants_ascending_thresholds_and_one_more_function() {
        let registry = NoiseRegistry::default();
        let select = |thresholds: Value, functions: Value| {
            DensityCompiler::new(&registry).compile(
                &json!({"type":"minecraft:interval_select", "input":"minecraft:y",
                    "thresholds":thresholds, "functions":functions}),
                0,
            )
        };
        let mut compiler = DensityCompiler::new(&registry);
        let index = compiler
            .compile(
                &json!({"type":"minecraft:interval_select", "input":"minecraft:y",
                    "thresholds":[-0.5, 0.5], "functions":[1.0, 2.0, 3.0]}),
                0,
            )
            .unwrap();
        assert!(matches!(
            &compiler.nodes[index],
            DensityNode::IntervalSelect { thresholds, functions, .. }
                if thresholds == &[-0.5, 0.5] && functions.len() == 3
        ));
        assert!(select(json!([0.5, -0.5]), json!([1.0, 2.0, 3.0])).is_err());
        assert!(select(json!([0.5]), json!([1.0])).is_err());
    }

    #[test]
    fn vanilla_climate_functions_observe_overrides_and_cycle_validation() {
        let mut registry = NoiseRegistry::default();
        registry
            .functions
            .insert("minecraft:overworld/continents".into(), json!(1.0));
        let mut compiler = DensityCompiler::new(&registry);
        let index = compiler.reference("overworld/continents", 0).unwrap();
        assert!(matches!(compiler.nodes[index], DensityNode::Constant(1.0)));

        registry.functions.remove("minecraft:overworld/continents");
        registry.functions.insert(
            "minecraft:shift_x".into(),
            json!("minecraft:overworld/continents"),
        );
        let error = DensityCompiler::new(&registry)
            .reference("overworld/continents", 0)
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("ciclo en la función de densidad")
        );
    }

    #[test]
    fn accepts_the_nether_blended_noise_parameters_and_enforces_the_codec_ranges() {
        let registry = NoiseRegistry::default();
        let source = json!({
            "type":"minecraft:old_blended_noise", "xz_scale":0.25, "y_scale":0.375,
            "xz_factor":80.0, "y_factor":60.0, "smear_scale_multiplier":8.0
        });
        DensityCompiler::new(&registry).compile(&source, 0).unwrap();
        for id in ["overworld", "nether", "end"] {
            let id = format!("minecraft:{id}/base_3d_noise");
            DensityCompiler::new(&registry)
                .compile(&json!(id), 0)
                .unwrap();
        }
        // The 26.3 surface chain: interpolated(16, 1), find_top_surface, div, offset and factor.
        for id in ["chunk_surface_level", "sloped_cheese"] {
            let id = format!("minecraft:overworld/{id}");
            DensityCompiler::new(&registry)
                .compile(&json!(id), 0)
                .unwrap();
        }
        for (field, outside) in [
            ("y_factor", 0.0),
            ("xz_scale", 1001.0),
            ("smear_scale_multiplier", 8.1),
        ] {
            let mut invalid = source.clone();
            invalid[field] = json!(outside);
            assert!(
                DensityCompiler::new(&registry)
                    .compile(&invalid, 0)
                    .unwrap_err()
                    .to_string()
                    .contains(field)
            );
        }
    }

    #[test]
    fn noise_debug_functions_do_not_change_the_world_fingerprint() {
        let mut source = json!({
            "sea_level":32, "default_block":"minecraft:netherrack", "default_fluid":"minecraft:lava",
            "noise":{"min_y":0,"height":128}, "material_rule":"minecraft:nether",
            "noise_router":{
                "final_density":0, "chunk_surface_level":0, "temperature":0, "vegetation":0,
                "continents":0, "erosion":0, "depth":0, "ridges":0
            },
            "spawn_target":[]
        });
        let registry = NoiseRegistry::default();
        let base: NoiseSettings = serde_json::from_value(source.clone()).unwrap();
        source["debug_functions"] = json!([{"label":"diagnostic", "function":0}]);
        let debug: NoiseSettings = serde_json::from_value(source.clone()).unwrap();
        assert_eq!(
            base.compile(&registry).unwrap().fingerprint,
            debug.compile(&registry).unwrap().fingerprint
        );
        source["debug_functions"][0]["label"] = json!(42);
        assert!(serde_json::from_value::<NoiseSettings>(source).is_err());
    }

    #[test]
    fn fingerprints_the_surface_and_exclusion_functions_of_an_aquifer() {
        let settings: NoiseSettings = serde_json::from_value(json!({
            "sea_level":32, "default_block":"minecraft:netherrack", "default_fluid":"minecraft:lava",
            "noise":{"min_y":0,"height":128}, "material_rule":"minecraft:nether",
            "noise_router":{
                "final_density":0, "chunk_surface_level":0, "temperature":0, "vegetation":0,
                "continents":0, "erosion":0, "depth":0, "ridges":0
            },
            "aquifers":{
                "barrier":0, "fluid_level_floodedness":0, "fluid_level_spread":0,
                "lava":{"type":"minecraft:noise","noise":"minecraft:aquifer_lava","xz_scale":1,"y_scale":1},
                "surface_level":"example:surface", "exclusion":"example:exclude"
            },
            "spawn_target":[]
        }))
        .unwrap();
        let mut registry = NoiseRegistry::default();
        registry
            .functions
            .insert("example:surface".into(), json!(48));
        registry
            .functions
            .insert("example:exclude".into(), json!(0));
        let initial = settings.compile(&registry).unwrap().fingerprint;
        registry
            .functions
            .insert("example:surface".into(), json!(64));
        let changed_surface = settings.compile(&registry).unwrap().fingerprint;
        assert_ne!(initial, changed_surface);
        registry
            .functions
            .insert("example:exclude".into(), json!(1));
        assert_ne!(
            changed_surface,
            settings.compile(&registry).unwrap().fingerprint
        );
        registry.functions.remove("example:surface");
        assert!(
            settings
                .compile(&registry)
                .err()
                .unwrap()
                .to_string()
                .contains("example:surface")
        );
    }
}

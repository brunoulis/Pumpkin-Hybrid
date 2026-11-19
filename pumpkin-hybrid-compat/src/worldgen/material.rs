use super::{NoiseParameters, density::resource_id};
use crate::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const NATIVE_RULES: &[&str] = &[
    "minecraft:overworld",
    "minecraft:amplified",
    "minecraft:large_biomes",
    "minecraft:nether",
    "minecraft:end",
    "minecraft:bedrock_floor",
    "minecraft:bedrock_roof",
    "minecraft:overworld_caves",
    "minecraft:overworld_floating_islands",
];

#[derive(Default)]
pub struct MaterialRegistry {
    pub rules: BTreeMap<String, Value>,
    pub conditions: BTreeMap<String, Value>,
}

pub enum CompiledMaterial {
    Builtin(String),
    Custom(MaterialRule),
}

#[derive(Serialize)]
pub enum MaterialRule {
    Block(MaterialBlock),
    Sequence(Vec<MaterialRule>),
    Condition(MaterialCondition, Box<MaterialRule>),
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum MaterialBlock {
    Name(String),
    State {
        id: String,
        #[serde(default)]
        properties: BTreeMap<String, String>,
    },
}

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
enum RuleInput {
    #[serde(rename = "minecraft:block", alias = "block")]
    Block { result_state: MaterialBlock },
    #[serde(rename = "minecraft:sequence", alias = "sequence")]
    Sequence { sequence: Vec<Value> },
    #[serde(rename = "minecraft:condition", alias = "condition")]
    Condition { if_true: Value, then_run: Value },
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum MaterialCondition {
    #[serde(rename = "minecraft:biome", alias = "biome")]
    Biome { biome_is: Vec<String> },
    #[serde(rename = "minecraft:noise_threshold", alias = "noise_threshold")]
    NoiseThreshold {
        noise: String,
        min_threshold: f64,
        max_threshold: f64,
    },
    #[serde(rename = "minecraft:stone_depth", alias = "stone_depth")]
    StoneDepth {
        offset: i16,
        add_surface_depth: bool,
        secondary_depth_range: u16,
        surface_type: SurfaceType,
    },
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceType {
    Floor,
    Ceiling,
}

impl MaterialRegistry {
    pub(super) fn extend(&mut self, other: Self) -> Result<()> {
        for (kind, target, source) in [
            ("regla", &mut self.rules, other.rules),
            ("condición", &mut self.conditions, other.conditions),
        ] {
            for (id, value) in source {
                if target.insert(id.clone(), value).is_some() {
                    return Err(
                        format!("{kind} de material con identificador duplicado {id}").into(),
                    );
                }
            }
        }
        Ok(())
    }

    pub(super) fn validate(&self, parameters: &BTreeMap<String, NoiseParameters>) -> Result<()> {
        for id in self.conditions.keys() {
            self.condition(&Value::String(id.clone()), parameters)?;
        }
        for id in self.rules.keys() {
            self.compile(&Value::String(id.clone()), parameters)?;
        }
        Ok(())
    }

    pub(super) fn compile(
        &self,
        source: &Value,
        parameters: &BTreeMap<String, NoiseParameters>,
    ) -> Result<(CompiledMaterial, BTreeSet<String>)> {
        if let Some(id) = source.as_str() {
            let id = resource_id(id)?;
            if NATIVE_RULES.contains(&id.as_str()) {
                return Ok((CompiledMaterial::Builtin(id), BTreeSet::new()));
            }
        }
        let mut compiler = MaterialCompiler {
            material: self,
            parameters,
            visiting: BTreeSet::new(),
            noise: BTreeSet::new(),
            nodes: 0,
        };
        let rule = compiler.rule(source, 0)?;
        Ok((CompiledMaterial::Custom(rule), compiler.noise))
    }

    fn condition<'a>(
        &'a self,
        mut source: &'a Value,
        parameters: &BTreeMap<String, NoiseParameters>,
    ) -> Result<MaterialCondition> {
        let mut visited = BTreeSet::new();
        while let Some(id) = source.as_str() {
            let id = resource_id(id)?;
            if !visited.insert(id.clone()) {
                return Err(format!("ciclo en la condición de material {id}").into());
            }
            source = self
                .conditions
                .get(&id)
                .ok_or_else(|| format!("condición de material desconocida {id}"))?;
        }
        let mut condition: MaterialCondition = serde_json::from_value(source.clone())
            .map_err(|error| format!("condición de material {visited:?}: {error}"))?;
        match &mut condition {
            MaterialCondition::Biome { biome_is } => {
                for id in biome_is {
                    *id = resource_id(id)?;
                }
            }
            MaterialCondition::NoiseThreshold {
                noise,
                min_threshold,
                max_threshold,
            } => {
                *noise = resource_id(noise)?;
                parameters
                    .get(noise)
                    .ok_or_else(|| {
                        format!(
                            "parámetros de ruido desconocidos {noise} en la condición de material"
                        )
                    })?
                    .validate()
                    .map_err(|error| format!("{noise}: {error}"))?;
                if !min_threshold.is_finite()
                    || !max_threshold.is_finite()
                    || min_threshold > max_threshold
                {
                    return Err("umbrales de ruido de material inválidos".into());
                }
            }
            MaterialCondition::StoneDepth { .. } => {}
        }
        Ok(condition)
    }
}

struct MaterialCompiler<'a> {
    material: &'a MaterialRegistry,
    parameters: &'a BTreeMap<String, NoiseParameters>,
    visiting: BTreeSet<String>,
    noise: BTreeSet<String>,
    nodes: usize,
}

impl MaterialCompiler<'_> {
    fn rule(&mut self, source: &Value, depth: usize) -> Result<MaterialRule> {
        if depth >= 96 || self.nodes >= 4096 {
            return Err("grafo de reglas de material fuera del límite del perfil".into());
        }
        self.nodes += 1;
        if let Some(id) = source.as_str() {
            let id = resource_id(id)?;
            if !self.visiting.insert(id.clone()) {
                return Err(format!("ciclo en la regla de material {id}").into());
            }
            let rule = self
                .material
                .rules
                .get(&id)
                .ok_or_else(|| format!("regla de material desconocida {id}"))?;
            let compiled = self
                .rule(rule, depth + 1)
                .map_err(|error| format!("{id}: {error}"))?;
            self.visiting.remove(&id);
            return Ok(compiled);
        }
        Ok(match serde_json::from_value(source.clone())? {
            RuleInput::Block { result_state } => {
                resource_id(match &result_state {
                    MaterialBlock::Name(id) | MaterialBlock::State { id, .. } => id,
                })?;
                MaterialRule::Block(result_state)
            }
            RuleInput::Sequence { sequence } => MaterialRule::Sequence(
                sequence
                    .iter()
                    .map(|rule| self.rule(rule, depth + 1))
                    .collect::<Result<_>>()?,
            ),
            RuleInput::Condition { if_true, then_run } => {
                let condition = self.material.condition(&if_true, self.parameters)?;
                if let MaterialCondition::NoiseThreshold { noise, .. } = &condition {
                    self.noise.insert(noise.clone());
                }
                MaterialRule::Condition(condition, Box::new(self.rule(&then_run, depth + 1)?))
            }
        })
    }
}

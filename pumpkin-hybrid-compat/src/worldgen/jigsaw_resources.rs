use serde::Deserialize;

use super::{MaterialBlock, density::resource_id, jigsaw_structure::LiquidSettings};
use crate::Result;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FabricProcessorList {
    pub processors: Vec<FabricProcessor>,
}

#[derive(Deserialize)]
#[serde(tag = "processor_type", deny_unknown_fields)]
pub enum FabricProcessor {
    #[serde(rename = "minecraft:rule")]
    Rule {
        rules: Vec<ProcessorRule>,
        #[serde(rename = "name")]
        _name: Option<String>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProcessorRule {
    pub input_predicate: ProcessorPredicate,
    pub location_predicate: ProcessorPredicate,
    #[serde(rename = "position_predicate")]
    _position_predicate: Option<AnyPosition>,
    pub output_state: MaterialBlock,
}

#[derive(Deserialize)]
#[serde(tag = "predicate_type", deny_unknown_fields)]
enum AnyPosition {
    #[serde(rename = "minecraft:always_true")]
    AlwaysTrue {},
}

#[derive(Deserialize)]
#[serde(tag = "predicate_type", deny_unknown_fields)]
pub enum ProcessorPredicate {
    #[serde(rename = "minecraft:always_true")]
    AlwaysTrue {},
    #[serde(rename = "minecraft:block_match")]
    BlockMatch { block: String },
    #[serde(rename = "minecraft:random_block_match")]
    RandomBlockMatch { block: String, probability: f32 },
}

impl FabricProcessorList {
    pub(super) fn validate(&mut self) -> Result<()> {
        for FabricProcessor::Rule { rules, .. } in &mut self.processors {
            for rule in rules {
                rule.input_predicate.validate()?;
                rule.location_predicate.validate()?;
            }
        }
        Ok(())
    }
}

impl ProcessorPredicate {
    fn validate(&mut self) -> Result<()> {
        match self {
            Self::AlwaysTrue {} => {}
            Self::BlockMatch { block } => *block = resource_id(block)?,
            Self::RandomBlockMatch { block, probability } => {
                if !(0.0..=1.0).contains(probability) {
                    return Err("rule: probability fuera de 0..=1".into());
                }
                *block = resource_id(block)?;
            }
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FabricTemplatePool {
    #[serde(rename = "name")]
    _name: Option<String>,
    pub fallback: String,
    pub elements: Vec<WeightedPoolElement>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WeightedPoolElement {
    pub weight: u32,
    pub element: PoolElement,
}

#[derive(Deserialize)]
#[serde(tag = "element_type", deny_unknown_fields)]
pub enum PoolElement {
    #[serde(rename = "minecraft:empty_pool_element")]
    Empty {
        #[serde(rename = "projection")]
        _projection: Option<Projection>,
    },
    #[serde(rename = "minecraft:single_pool_element")]
    Single(TemplateElement),
    #[serde(rename = "minecraft:legacy_single_pool_element")]
    LegacySingle(TemplateElement),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateElement {
    pub projection: Projection,
    pub location: String,
    pub processors: String,
    pub override_liquid_settings: Option<LiquidSettings>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Projection {
    Rigid,
    TerrainMatching,
}

impl FabricTemplatePool {
    pub(super) fn validate(&mut self) -> Result<()> {
        self.fallback = resource_id(&self.fallback)?;
        let mut total = 0u64;
        for weighted in &mut self.elements {
            if !(1..=150).contains(&weighted.weight) {
                return Err("template_pool: weight fuera de 1..=150".into());
            }
            total += u64::from(weighted.weight);
            if let PoolElement::Single(element) | PoolElement::LegacySingle(element) =
                &mut weighted.element
            {
                element.location = resource_id(&element.location)?;
                element.processors = resource_id(&element.processors)?;
            }
        }
        if total > i32::MAX as u64 {
            return Err("template_pool: suma de pesos fuera del rango de Java".into());
        }
        Ok(())
    }

    pub fn visit_references(&self, visit: &mut impl FnMut(&'static str, &str)) {
        visit("template_pool", &self.fallback);
        for weighted in &self.elements {
            if let PoolElement::Single(element) | PoolElement::LegacySingle(element) =
                &weighted.element
            {
                visit("structure_template", &element.location);
                visit("processor_list", &element.processors);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_liquid_overrides_for_both_single_pool_elements() {
        for kind in [
            "minecraft:single_pool_element",
            "minecraft:legacy_single_pool_element",
        ] {
            let mut pool = json!({
                "fallback": "minecraft:empty",
                "elements": [{"weight": 1, "element": {
                    "element_type": kind,
                    "location": "example:slab",
                    "projection": "rigid",
                    "processors": "minecraft:empty"
                }}]
            });
            let element = &mut pool["elements"][0]["element"];
            for setting in ["apply_waterlogging", "ignore_waterlogging"] {
                let mut with_setting = element.clone();
                with_setting["override_liquid_settings"] = json!(setting);
                let _ = serde_json::from_value::<PoolElement>(with_setting).unwrap();
            }
            element["override_liquid_settings"] = json!("unknown");
            assert!(serde_json::from_value::<FabricTemplatePool>(pool).is_err());
        }
    }
}

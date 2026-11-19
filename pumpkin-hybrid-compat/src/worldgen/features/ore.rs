use super::{MaterialBlock, resource_id};
use crate::Result;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OreDefinition {
    pub size: u8,
    pub discard_chance_on_air_exposure: f32,
    pub targets: Vec<OreTarget>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OreTarget {
    pub target: Rule,
    pub state: MaterialBlock,
}

#[derive(Deserialize)]
#[serde(tag = "predicate_type", deny_unknown_fields)]
pub enum Rule {
    #[serde(rename = "minecraft:always_true", alias = "always_true")]
    AlwaysTrue {},
    #[serde(rename = "minecraft:block_match", alias = "block_match")]
    BlockMatch { block: String },
    #[serde(rename = "minecraft:blockstate_match", alias = "blockstate_match")]
    BlockStateMatch { block_state: MaterialBlock },
    #[serde(rename = "minecraft:tag_match", alias = "tag_match")]
    TagMatch { tag: String },
    #[serde(rename = "minecraft:random_block_match", alias = "random_block_match")]
    RandomBlockMatch { block: String, probability: f32 },
    #[serde(
        rename = "minecraft:random_blockstate_match",
        alias = "random_blockstate_match"
    )]
    RandomBlockStateMatch {
        block_state: MaterialBlock,
        probability: f32,
    },
    #[serde(rename = "minecraft:any_of", alias = "any_of")]
    AnyOf { rules: Vec<Rule> },
    #[serde(rename = "minecraft:all_of", alias = "all_of")]
    AllOf { rules: Vec<Rule> },
    #[serde(rename = "minecraft:not", alias = "not")]
    Not { rule: Box<Rule> },
    #[serde(rename = "minecraft:height_match", alias = "height_match")]
    HeightMatch {
        min_inclusive: i32,
        max_inclusive: i32,
    },
}

impl OreDefinition {
    pub(super) fn validate(&mut self) -> Result<()> {
        if self.size > 64 {
            return Err("ore: size debe estar dentro de 0..=64".into());
        }
        validate_chance(
            "discard_chance_on_air_exposure",
            self.discard_chance_on_air_exposure,
        )?;
        for target in &mut self.targets {
            target.validate()?;
        }
        Ok(())
    }
}

impl OreTarget {
    pub(super) fn validate(&mut self) -> Result<()> {
        self.target.validate()
    }
}

fn validate_chance(field: &str, chance: f32) -> Result<()> {
    if !(0.0..=1.0).contains(&chance) {
        return Err(format!("ore: {field} fuera de 0..=1").into());
    }
    Ok(())
}

impl Rule {
    fn validate(&mut self) -> Result<()> {
        match self {
            Self::AlwaysTrue {} | Self::BlockStateMatch { .. } => {}
            Self::BlockMatch { block } => *block = resource_id(block)?,
            Self::TagMatch { tag } => *tag = resource_id(tag.strip_prefix('#').unwrap_or(tag))?,
            Self::RandomBlockMatch { block, probability } => {
                *block = resource_id(block)?;
                validate_chance("probability", *probability)?;
            }
            Self::RandomBlockStateMatch { probability, .. } => {
                validate_chance("probability", *probability)?;
            }
            Self::Not { rule } => rule.validate()?,
            Self::AnyOf { rules } | Self::AllOf { rules } => {
                for rule in rules {
                    rule.validate()?;
                }
            }
            Self::HeightMatch {
                min_inclusive,
                max_inclusive,
            } => {
                if min_inclusive > max_inclusive {
                    return Err("ore: intervalo invertido en height_match".into());
                }
            }
        }
        Ok(())
    }
}

use pumpkin_hybrid_compat::{
    Result,
    worldgen::ore::{OreDefinition, OreTarget as TargetDefinition, Rule},
};
use pumpkin_world::generation::{
    feature::features::ore::{OreFeature, OreTarget},
    rule::{
        RuleTest, block_match::BlockMatchRuleTest, block_state_match::BlockStateMatchRuleTest,
        random_block_match::RandomBlockMatchRuleTest,
        random_block_state_match::RandomBlockStateMatchRuleTest, tag_match::TagMatchRuleTest,
    },
};

use super::{block_id, block_tag};
use crate::material::block_state;

pub(super) fn compile_targets(
    definitions: &[TargetDefinition],
    sources: &mut String,
) -> Result<Vec<OreTarget>> {
    definitions
        .iter()
        .map(|entry| {
            Ok(OreTarget {
                target: rule(&entry.target, sources)?,
                state: block_state(entry.state.clone())?,
            })
        })
        .collect()
}

pub(super) fn compile(definition: &OreDefinition, sources: &mut String) -> Result<OreFeature> {
    Ok(OreFeature {
        size: i32::from(definition.size),
        discard_chance_on_air_exposure: definition.discard_chance_on_air_exposure,
        targets: compile_targets(&definition.targets, sources)?,
    })
}

fn rule(definition: &Rule, sources: &mut String) -> Result<RuleTest> {
    Ok(match definition {
        Rule::AlwaysTrue {} => RuleTest::AlwaysTrue,
        Rule::BlockMatch { block } => RuleTest::BlockMatch(BlockMatchRuleTest {
            block: block_id(block)?,
        }),
        Rule::BlockStateMatch { block_state: state } => {
            RuleTest::BlockStateMatch(BlockStateMatchRuleTest {
                block_state: block_state(state.clone())?.id,
            })
        }
        Rule::TagMatch { tag } => RuleTest::TagMatch(TagMatchRuleTest {
            tag: block_tag(tag, sources)?,
        }),
        Rule::RandomBlockMatch { block, probability } => {
            RuleTest::RandomBlockMatch(RandomBlockMatchRuleTest {
                block: block_id(block)?,
                probability: *probability,
            })
        }
        Rule::RandomBlockStateMatch {
            block_state: state,
            probability,
        } => RuleTest::RandomBlockStateMatch(RandomBlockStateMatchRuleTest {
            block_state: block_state(state.clone())?.id,
            probability: *probability,
        }),
        Rule::AnyOf { rules } | Rule::AllOf { rules } => {
            let compiled = rules
                .iter()
                .map(|entry| rule(entry, sources))
                .collect::<Result<_>>()?;
            if matches!(definition, Rule::AnyOf { .. }) {
                RuleTest::AnyOf(compiled)
            } else {
                RuleTest::AllOf(compiled)
            }
        }
        Rule::Not { rule: inner } => RuleTest::Not(Box::new(rule(inner, sources)?)),
        Rule::HeightMatch {
            min_inclusive,
            max_inclusive,
        } => RuleTest::HeightMatch {
            min_inclusive: *min_inclusive,
            max_inclusive: *max_inclusive,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pumpkin_data::Block;
    use pumpkin_util::random::{RandomGenerator, RandomImpl, xoroshiro128::Xoroshiro};

    #[test]
    fn random_block_predicate_compares_block_ids_and_only_samples_matches() {
        let rule = RandomBlockMatchRuleTest {
            block: Block::END_STONE.id,
            probability: 1.0,
        };
        let mut random = RandomGenerator::Xoroshiro(Xoroshiro::from_seed(881));
        let mut expected = RandomGenerator::Xoroshiro(Xoroshiro::from_seed(881));
        assert!(!rule.test(Block::STONE.default_state.id, &mut random));
        assert!(rule.test(Block::END_STONE.default_state.id, &mut random));
        expected.next_f32();
        assert_eq!(random.next_i32(), expected.next_i32());
    }
}

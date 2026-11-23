use pumpkin_util::math::int_provider::{IntProvider, NormalIntProvider, UniformIntProvider};
use serde::{Deserialize, Deserializer, de};

use super::{BlockSet, MaterialBlock, StateProvider, bounds};
use crate::Result;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeodeDefinition {
    pub blocks: GeodeBlocks,
    pub layers: GeodeLayers,
    pub crack: GeodeCrack,
    #[serde(default = "potential_chance")]
    pub use_potential_placements_chance: f64,
    #[serde(default)]
    pub use_alternate_layer0_chance: f64,
    #[serde(default = "require_alternate")]
    pub placements_require_layer0_alternate: bool,
    #[serde(default = "outer_wall_distance")]
    pub outer_wall_distance: IntProvider,
    #[serde(default = "distribution_points")]
    pub distribution_points: IntProvider,
    #[serde(default = "point_offset")]
    pub point_offset: IntProvider,
    #[serde(default = "min_offset")]
    pub min_gen_offset: i32,
    #[serde(default = "max_offset")]
    pub max_gen_offset: i32,
    #[serde(default = "noise_multiplier")]
    pub noise_multiplier: f64,
    pub invalid_blocks_threshold: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeodeBlocks {
    pub filling_provider: StateProvider,
    pub inner_layer_provider: StateProvider,
    pub alternate_inner_layer_provider: StateProvider,
    pub middle_layer_provider: StateProvider,
    pub outer_layer_provider: StateProvider,
    pub inner_placements: Vec<MaterialBlock>,
    pub cannot_replace: BlockSet,
    pub invalid_blocks: BlockSet,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GeodeLayers {
    pub filling: f64,
    pub inner_layer: f64,
    pub middle_layer: f64,
    pub outer_layer: f64,
}

impl Default for GeodeLayers {
    fn default() -> Self {
        Self {
            filling: 1.7,
            inner_layer: 2.2,
            middle_layer: 3.2,
            outer_layer: 4.2,
        }
    }
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GeodeCrack {
    pub generate_crack_chance: f64,
    pub base_crack_size: f64,
    #[serde(deserialize_with = "decode_crack_offset")]
    pub crack_point_offset: i32,
}

impl Default for GeodeCrack {
    fn default() -> Self {
        Self {
            generate_crack_chance: 1.0,
            base_crack_size: 2.0,
            crack_point_offset: 2,
        }
    }
}

fn decode_crack_offset<'de, D: Deserializer<'de>>(input: D) -> std::result::Result<i32, D::Error> {
    // Minecraft's JSON integer codec uses Number.intValue before applying the range.
    let offset = f64::deserialize(input)?.trunc();
    if !(0.0..=10.0).contains(&offset) {
        return Err(de::Error::custom("crack_point_offset fuera de 0..=10"));
    }
    Ok(offset as i32)
}

const fn potential_chance() -> f64 {
    0.35
}
const fn require_alternate() -> bool {
    true
}
const fn min_offset() -> i32 {
    -16
}
const fn max_offset() -> i32 {
    16
}
const fn noise_multiplier() -> f64 {
    0.05
}

const fn outer_wall_distance() -> IntProvider {
    IntProvider::Object(NormalIntProvider::Uniform(UniformIntProvider::new(4, 5)))
}

const fn distribution_points() -> IntProvider {
    IntProvider::Object(NormalIntProvider::Uniform(UniformIntProvider::new(3, 4)))
}

const fn point_offset() -> IntProvider {
    IntProvider::Object(NormalIntProvider::Uniform(UniformIntProvider::new(1, 2)))
}

impl GeodeDefinition {
    pub(super) fn validate(&mut self) -> Result<()> {
        // Vanilla reads both as plain ints; the bound only caps the scanned cube for a hostile
        // JAR. Writes past the generation area are dropped, as in `WorldGenRegion`.
        if self.min_gen_offset < -64
            || self.max_gen_offset > 64
            || self.min_gen_offset > self.max_gen_offset
        {
            return Err(
                "min_gen_offset y max_gen_offset deben definir un rango dentro de -64..=64".into(),
            );
        }
        for (name, value, lower, upper) in [
            ("filling", self.layers.filling, 0.01, 50.0),
            ("inner_layer", self.layers.inner_layer, 0.01, 50.0),
            ("middle_layer", self.layers.middle_layer, 0.01, 50.0),
            ("outer_layer", self.layers.outer_layer, 0.01, 50.0),
            (
                "generate_crack_chance",
                self.crack.generate_crack_chance,
                0.0,
                1.0,
            ),
            ("base_crack_size", self.crack.base_crack_size, 0.0, 5.0),
            (
                "use_potential_placements_chance",
                self.use_potential_placements_chance,
                0.0,
                1.0,
            ),
            (
                "use_alternate_layer0_chance",
                self.use_alternate_layer0_chance,
                0.0,
                1.0,
            ),
            ("noise_multiplier", self.noise_multiplier, 0.0, 1.0),
        ] {
            if !(lower..=upper).contains(&value) {
                return Err(format!("{name} fuera de {lower}..={upper}").into());
            }
        }
        if self.blocks.inner_placements.is_empty() && self.use_potential_placements_chance > 0.0 {
            return Err(
                "inner_placements requiere estados si la geoda puede colocar cristales".into(),
            );
        }
        bounds(&self.outer_wall_distance, "outer_wall_distance", 1, 20)?;
        bounds(&self.distribution_points, "distribution_points", 1, 20)?;
        bounds(&self.point_offset, "point_offset", 0, 10)?;
        self.blocks.cannot_replace.validate()?;
        self.blocks.invalid_blocks.validate()?;
        for provider in [
            &mut self.blocks.filling_provider,
            &mut self.blocks.inner_layer_provider,
            &mut self.blocks.alternate_inner_layer_provider,
            &mut self.blocks.middle_layer_provider,
            &mut self.blocks.outer_layer_provider,
        ] {
            provider.validate()?;
        }
        Ok(())
    }
}

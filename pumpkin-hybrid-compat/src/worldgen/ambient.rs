use serde::{Deserialize, Deserializer, Serialize};

use super::tags::valid_resource_id;
use crate::Result;

#[derive(Default)]
pub struct AmbientReferences {
    pub sounds: Vec<String>,
    pub particles: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AmbientSounds {
    #[serde(rename = "loop", default, deserialize_with = "present")]
    loop_sound: Option<String>,
    #[serde(default, deserialize_with = "present")]
    mood: Option<AmbientMood>,
    #[serde(default, deserialize_with = "present")]
    additions: Option<Additions>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BackgroundMusic {
    #[serde(default, deserialize_with = "present")]
    default: Option<MusicTrack>,
    #[serde(default, deserialize_with = "present")]
    creative: Option<MusicTrack>,
    #[serde(default, deserialize_with = "present")]
    underwater: Option<MusicTrack>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MusicTrack {
    sound: String,
    min_delay: i32,
    max_delay: i32,
    #[serde(rename = "replace_current_music", default)]
    _replace_current_music: bool,
}

fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> std::result::Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AmbientMood {
    block_search_extent: u8,
    offset: f64,
    sound: String,
    tick_delay: u32,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Additions {
    Single(AmbientAddition),
    Multiple(Vec<AmbientAddition>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AmbientAddition {
    sound: String,
    tick_chance: f64,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum AmbientParticles {
    Direct(Vec<AmbientParticle>),
    Modified(AppendedParticles),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AppendedParticles {
    modifier: ParticleModifier,
    argument: Vec<AmbientParticle>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum ParticleModifier {
    Append,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AmbientParticle {
    particle: SimpleParticle,
    probability: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SimpleParticle {
    #[serde(rename = "type")]
    name: String,
}

impl AmbientReferences {
    pub(super) fn register_music(&mut self, value: serde_json::Value) -> Result<()> {
        let music: BackgroundMusic = serde_json::from_value(value)?;
        let tracks = [music.default, music.creative, music.underwater];
        for track in tracks.iter().flatten() {
            if !(0..=track.max_delay).contains(&track.min_delay) {
                return Err("se requiere 0 <= min_delay <= max_delay".into());
            }
            if !valid_resource_id(&track.sound) {
                return Err(format!("identificador de sonido inválido {:?}", track.sound).into());
            }
        }
        self.sounds
            .extend(tracks.into_iter().flatten().map(|track| track.sound));
        Ok(())
    }

    pub(super) fn register_sounds(&mut self, value: serde_json::Value) -> Result<()> {
        let sounds: AmbientSounds = serde_json::from_value(value)?;
        if let Some(mood) = sounds.mood {
            if mood.tick_delay == 0 || mood.tick_delay > i32::MAX as u32 || !mood.offset.is_finite()
            {
                return Err("mood requiere tick_delay positivo y offset finito".into());
            }
            self.sounds.push(mood.sound);
        }
        self.sounds.extend(sounds.loop_sound);
        let additions = match sounds.additions {
            Some(Additions::Single(addition)) => vec![addition],
            Some(Additions::Multiple(additions)) => additions,
            None => Vec::new(),
        };
        for addition in additions {
            if !(0.0..=1.0).contains(&addition.tick_chance) {
                return Err("additions.tick_chance debe estar entre 0 y 1".into());
            }
            self.sounds.push(addition.sound);
        }
        if let Some(id) = self.sounds.iter().find(|id| !valid_resource_id(id)) {
            return Err(format!("identificador de sonido inválido {id:?}").into());
        }
        Ok(())
    }

    pub(super) fn register_particles(&mut self, value: serde_json::Value) -> Result<()> {
        let particles = match serde_json::from_value(value)? {
            AmbientParticles::Direct(particles) => particles,
            AmbientParticles::Modified(AppendedParticles {
                modifier: ParticleModifier::Append,
                argument,
            }) => argument,
        };
        for particle in particles {
            if !(0.0..=1.0).contains(&particle.probability) {
                return Err("probability debe estar entre 0 y 1".into());
            }
            let id = particle.particle.name;
            if !valid_resource_id(&id) {
                return Err(format!("identificador de partícula inválido {id:?}").into());
            }
            self.particles.push(id);
        }
        Ok(())
    }
}

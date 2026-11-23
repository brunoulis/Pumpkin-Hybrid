//! Numeric Animated Java keyframes compiled at Minecraft's 20 Hz tick rate.

use super::filament_blueprint::{BlueprintNode, RestPose};
use crate::Result;
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PartPose {
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: f32,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum LoopMode {
    Once,
    Hold,
    Loop,
}

#[derive(Deserialize)]
pub(super) struct ClipSource {
    length: f32,
    #[serde(rename = "loop")]
    mode: LoopMode,
    #[serde(default)]
    start_delay: String,
    #[serde(default)]
    loop_delay: String,
    #[serde(default)]
    anim_time_update: String,
    #[serde(default)]
    animators: BTreeMap<String, Animator>,
}

#[derive(Deserialize)]
struct Animator {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    keyframes: Vec<Keyframe>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Channel {
    Position,
    Rotation,
    Scale,
}

#[derive(Clone, Copy, Deserialize, Debug)]
#[serde(rename_all = "lowercase")]
enum Interpolation {
    Linear,
    Catmullrom,
    Step,
}

#[derive(Deserialize)]
struct Keyframe {
    channel: Channel,
    time: f32,
    interpolation: Interpolation,
    easing: Option<String>,
    data_points: Vec<BTreeMap<String, Value>>,
}

#[derive(Clone, Copy)]
struct Key {
    time: f32,
    value: [f32; 3],
    interpolation: Interpolation,
}

type Tracks = [Vec<Key>; 3];

pub struct AnimationClip {
    frames: Vec<Box<[PartPose]>>,
    mode: LoopMode,
}

impl AnimationClip {
    pub fn frame(&self, tick: usize) -> Option<&[PartPose]> {
        let last = self.frames.len() - 1;
        let index = match self.mode {
            LoopMode::Loop => tick % self.frames.len(),
            LoopMode::Hold => tick.min(last),
            LoopMode::Once if tick > last => return None,
            LoopMode::Once => tick,
        };
        Some(&self.frames[index])
    }
}

impl ClipSource {
    pub(super) fn bake(self, nodes: &[BlueprintNode], parts: usize) -> Result<AnimationClip> {
        let frames = ((self.length / 0.05).round() as usize).saturating_add(1);
        if !(0.0..=120.0).contains(&self.length) || nodes.len().saturating_mul(frames) > 200_000 {
            return Err("duración o tamaño de animación fuera del contrato".into());
        }
        if [&self.start_delay, &self.loop_delay, &self.anim_time_update]
            .into_iter()
            .any(|value| !matches!(value.trim(), "" | "0" | "0.0"))
        {
            return Err("retardo o reloj de animación fuera del contrato".into());
        }

        let known: BTreeSet<&str> = nodes.iter().map(|node| node.id.as_str()).collect();
        let mut animators = BTreeMap::new();
        for (id, animator) in self.animators {
            if animator.keyframes.is_empty() {
                continue;
            }
            if animator.kind != "bone" || !known.contains(id.as_str()) {
                return Err(format!("animador o efectos fuera del contrato {id}").into());
            }
            let mut tracks: Tracks = Default::default();
            for key in animator.keyframes {
                if !key.time.is_finite()
                    || key.time < 0.0
                    || !matches!(key.easing.as_deref(), None | Some("linear"))
                    || key.data_points.len() != 1
                {
                    return Err(format!("keyframe fuera del contrato en {id}").into());
                }
                let mut value = [0.0; 3];
                for (axis, output) in ["x", "y", "z"].into_iter().zip(&mut value) {
                    *output = key.data_points[0]
                        .get(axis)
                        .and_then(|value| match value {
                            Value::String(value) => value.parse().ok(),
                            Value::Number(value) => value.as_f64().map(|number| number as f32),
                            _ => None,
                        })
                        .filter(|value: &f32| value.is_finite())
                        .ok_or_else(|| format!("componente {axis} no numérico en {id}"))?;
                }
                if matches!(key.channel, Channel::Scale)
                    && (value[0] != value[1] || value[1] != value[2] || value[0] <= 0.0)
                {
                    return Err(format!("escala no uniforme o no positiva en {id}").into());
                }
                tracks[key.channel as usize].push(Key {
                    time: key.time,
                    value,
                    interpolation: key.interpolation,
                });
            }
            for track in &mut tracks {
                track.sort_by(|a, b| a.time.total_cmp(&b.time));
                if track.windows(2).any(|pair| pair[0].time == pair[1].time) {
                    return Err(format!("keyframe duplicado en {id}").into());
                }
            }
            animators.insert(id, tracks);
        }

        let mut poses = vec![RestPose::ROOT; nodes.len()];
        let mut result = Vec::with_capacity(frames);
        for frame in 0..frames {
            let mut output = Vec::with_capacity(parts);
            for (index, node) in nodes.iter().enumerate() {
                let parent = node.parent.map_or(RestPose::ROOT, |parent| poses[parent]);
                let [position, rotation, scale] =
                    animators
                        .get(&node.id)
                        .map_or([[0.0; 3], [0.0; 3], [1.0; 3]], |tracks| {
                            std::array::from_fn(|channel| {
                                sample(
                                    &tracks[channel],
                                    frame as f32 * 0.05,
                                    if channel == 2 { 1.0 } else { 0.0 },
                                )
                            })
                        });
                let offset = std::array::from_fn(|axis| node.offset[axis] + position[axis] / 16.0);
                let [x, y, z] = rotation;
                let rotation = [
                    node.rotation[0] - x,
                    node.rotation[1] - y,
                    node.rotation[2] + z,
                ];
                let mut pose = parent.child(offset, rotation);
                pose.scale *= scale[0];
                if !pose.scale.is_finite()
                    || pose.scale <= 0.0
                    || pose
                        .translation
                        .iter()
                        .chain(&pose.rotation)
                        .any(|value| !value.is_finite())
                {
                    return Err(format!("transformación de animación inválida {}", node.id).into());
                }
                poses[index] = pose;
                if let Some(scale) = node.part_scale {
                    output.push(pose.part(scale));
                }
            }
            result.push(output.into_boxed_slice());
        }
        Ok(AnimationClip {
            frames: result,
            mode: self.mode,
        })
    }
}

fn sample(keys: &[Key], time: f32, fallback: f32) -> [f32; 3] {
    let after = keys.partition_point(|key| key.time <= time);
    match (
        after.checked_sub(1).and_then(|index| keys.get(index)),
        keys.get(after),
    ) {
        (None, None) => [fallback; 3],
        (None, Some(key)) | (Some(key), None) => key.value,
        (Some(a), Some(b)) => {
            let t = (time - a.time) / (b.time - a.time);
            std::array::from_fn(|axis| {
                let v1 = a.value[axis];
                let v2 = b.value[axis];
                match b.interpolation {
                    Interpolation::Step => v1,
                    Interpolation::Linear => v1 + (v2 - v1) * t,
                    Interpolation::Catmullrom => {
                        let v0 = keys.get(after.wrapping_sub(2)).unwrap_or(a).value[axis];
                        let v3 = keys.get(after + 1).unwrap_or(b).value[axis];
                        let m1 = (v2 - v0) * 0.5;
                        let m2 = (v3 - v1) * 0.5;
                        let delta = v2 - v1;
                        ((m1 + m2 - 2.0 * delta) * t + 3.0 * delta - 2.0 * m1 - m2) * t * t
                            + m1 * t
                            + v1
                    }
                }
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolates_a_catmull_rom_segment_and_clamps_the_ends() {
        let key = |time, value| Key {
            time,
            value: [value; 3],
            interpolation: Interpolation::Catmullrom,
        };
        let track = [key(0.0, 0.0), key(1.0, 10.0), key(2.0, 10.0)];
        assert_eq!(sample(&track, -1.0, 0.0), [0.0; 3]);
        assert_eq!(sample(&track, 0.5, 0.0), [5.0; 3]);
        assert_eq!(sample(&track, 1.5, 0.0), [10.625; 3]);
        assert_eq!(sample(&track, 3.0, 0.0), [10.0; 3]);
    }
}

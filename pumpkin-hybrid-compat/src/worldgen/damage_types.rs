use crate::Result;
use serde::{Deserialize, Serialize};

/// A `damage_type/` registry entry with the fields of the Minecraft 26.3 codec.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FabricDamageType {
    pub message_id: String,
    pub scaling: DamageScaling,
    pub exhaustion: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effects: Option<DamageEffects>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub death_message_type: Option<DeathMessageType>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DamageScaling {
    Never,
    WhenCausedByLivingNonPlayer,
    Always,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DamageEffects {
    Hurt,
    Thorns,
    Drowning,
    Burning,
    Poking,
    Freezing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeathMessageType {
    Default,
    FallVariants,
    IntentionalGameDesign,
}

impl FabricDamageType {
    pub(super) fn parse(namespace: &str, bytes: &[u8]) -> Result<Self> {
        if namespace == "minecraft" {
            return Err("se requiere un tipo de daño con namespace propio".into());
        }
        let damage: Self = serde_json::from_slice(bytes)?;
        if !damage.exhaustion.is_finite() {
            return Err("exhaustion debe ser un número finito".into());
        }
        if damage.message_id.is_empty() {
            return Err("message_id no puede estar vacío".into());
        }
        Ok(damage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_codec_fields_and_rejects_vanilla_overrides_and_unknown_fields() {
        let json = br#"{"message_id":"backrooms.sanity","exhaustion":0,"scaling":"never",
            "effects":"poking","death_message_type":"default"}"#;
        let damage = FabricDamageType::parse("backrooms", json).unwrap();
        assert_eq!(damage.scaling, DamageScaling::Never);
        assert_eq!(damage.effects, Some(DamageEffects::Poking));
        assert_eq!(damage.death_message_type, Some(DeathMessageType::Default));
        assert_eq!(
            serde_json::to_value(&damage).unwrap(),
            serde_json::json!({"message_id":"backrooms.sanity","exhaustion":0.0,
                "scaling":"never","effects":"poking","death_message_type":"default"})
        );

        let minimal = br#"{"message_id":"example","exhaustion":0.1,
            "scaling":"when_caused_by_living_non_player"}"#;
        let damage = FabricDamageType::parse("example", minimal).unwrap();
        assert_eq!(damage.effects, None);
        assert!(FabricDamageType::parse("minecraft", minimal).is_err());

        for invalid in [
            &br#"{"message_id":"x","exhaustion":0,"scaling":"never","sound":"a"}"#[..],
            br#"{"message_id":"x","exhaustion":0,"scaling":"sometimes"}"#,
            br#"{"message_id":"x","scaling":"never"}"#,
            br#"{"message_id":"","exhaustion":0,"scaling":"never"}"#,
        ] {
            assert!(FabricDamageType::parse("example", invalid).is_err());
        }
    }
}

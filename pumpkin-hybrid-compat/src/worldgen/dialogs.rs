use super::tags::valid_resource_id;
use crate::Result;
use serde_json::{Map, Value};

/// A `dialog/` registry entry checked against the Minecraft 26.3 dialog codec.
pub struct FabricDialog {
    /// The original definition, sent to the client in the dialog registry.
    pub definition: Value,
    /// Dialog IDs and `#` tags the definition refers to.
    pub references: Vec<String>,
}

const COMMON: &[&str] = &[
    "type",
    "title",
    "external_title",
    "body",
    "inputs",
    "can_close_with_escape",
    "pause",
    "after_action",
];

impl FabricDialog {
    pub(super) fn parse(namespace: &str, bytes: &[u8]) -> Result<Self> {
        if namespace == "minecraft" {
            return Err("se requiere un diálogo con namespace propio".into());
        }
        let definition: Value = serde_json::from_slice(bytes)?;
        let mut references = Vec::new();
        dialog(&definition, &mut references)?;
        Ok(Self {
            definition,
            references,
        })
    }
}

fn bare(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

fn object<'a>(value: &'a Value, what: &str) -> Result<&'a Map<String, Value>> {
    value
        .as_object()
        .ok_or_else(|| format!("{what}: se requiere un objeto").into())
}

fn only(fields: &Map<String, Value>, allowed: &[&str], what: &str) -> Result<()> {
    match fields.keys().find(|key| !allowed.contains(&key.as_str())) {
        Some(key) => Err(format!("{what}: campo {key} fuera del contrato").into()),
        None => Ok(()),
    }
}

pub(super) fn text(value: &Value, what: &str) -> Result<()> {
    <pumpkin_util::text::TextComponent as serde::Deserialize>::deserialize(value)
        .map(|_| ())
        .map_err(|error| format!("{what}: texto inválido: {error}").into())
}

fn optional_text(fields: &Map<String, Value>, name: &str) -> Result<()> {
    fields.get(name).map_or(Ok(()), |value| text(value, name))
}

fn boolean(fields: &Map<String, Value>, name: &str) -> Result<()> {
    match fields.get(name) {
        Some(value) if !value.is_boolean() => Err(format!("{name} debe ser booleano").into()),
        _ => Ok(()),
    }
}

fn integer(fields: &Map<String, Value>, name: &str, min: i64, max: i64) -> Result<()> {
    match fields.get(name) {
        Some(value) if !value.as_i64().is_some_and(|n| (min..=max).contains(&n)) => {
            Err(format!("{name} debe ser un entero entre {min} y {max}").into())
        }
        _ => Ok(()),
    }
}

fn reference(id: &Value, references: &mut Vec<String>, allow_tag: bool) -> Result<()> {
    let id = id
        .as_str()
        .ok_or("se requiere un identificador de diálogo")?;
    let plain = id.strip_prefix('#').filter(|_| allow_tag).unwrap_or(id);
    if !valid_resource_id(plain) {
        return Err(format!("identificador de diálogo inválido {id:?}").into());
    }
    references.push(id.to_owned());
    Ok(())
}

fn dialog(value: &Value, references: &mut Vec<String>) -> Result<()> {
    let fields = object(value, "diálogo")?;
    let kind = fields
        .get("type")
        .and_then(Value::as_str)
        .map(bare)
        .ok_or("type requerido")?;
    let extra: &[&str] = match kind {
        "notice" => &["action"],
        "confirmation" => &["yes", "no"],
        "multi_action" => &["actions", "columns", "exit_action"],
        "server_links" | "dialog_list" => &["exit_action", "columns", "button_width"],
        _ => return Err(format!("tipo de diálogo {kind} fuera del contrato").into()),
    };
    let allowed: Vec<&str> = COMMON
        .iter()
        .chain(if kind == "dialog_list" {
            &["dialogs"][..]
        } else {
            &[]
        })
        .chain(extra)
        .copied()
        .collect();
    only(fields, &allowed, kind)?;
    text(fields.get("title").ok_or("title requerido")?, "title")?;
    optional_text(fields, "external_title")?;
    boolean(fields, "can_close_with_escape")?;
    boolean(fields, "pause")?;
    if let Some(after) = fields.get("after_action")
        && !after
            .as_str()
            .is_some_and(|after| matches!(after, "close" | "none" | "wait_for_response"))
    {
        return Err("after_action fuera del contrato".into());
    }
    if fields
        .get("inputs")
        .is_some_and(|inputs| !inputs.as_array().is_some_and(Vec::is_empty))
    {
        return Err("inputs: los campos de entrada están fuera del contrato".into());
    }
    match fields.get("body") {
        Some(Value::Array(bodies)) => bodies.iter().try_for_each(body)?,
        Some(single) => body(single)?,
        None => {}
    }
    integer(fields, "columns", 1, i64::from(i32::MAX))?;
    integer(fields, "button_width", 1, 1024)?;
    for name in ["action", "yes", "no", "exit_action"] {
        if let Some(button) = fields.get(name) {
            action_button(button, references)?;
        }
    }
    for name in ["yes", "no"] {
        if kind == "confirmation" && !fields.contains_key(name) {
            return Err(format!("{name} requerido").into());
        }
    }
    if kind == "multi_action" {
        let actions = fields
            .get("actions")
            .and_then(Value::as_array)
            .filter(|actions| !actions.is_empty())
            .ok_or("actions: se requiere una lista no vacía")?;
        for button in actions {
            action_button(button, references)?;
        }
    }
    if kind == "dialog_list" {
        match fields.get("dialogs").ok_or("dialogs requerido")? {
            Value::Array(ids) => {
                for id in ids {
                    reference(id, references, false)?;
                }
            }
            id => reference(id, references, true)?,
        }
    }
    Ok(())
}

fn body(value: &Value) -> Result<()> {
    let fields = object(value, "body")?;
    match fields.get("type").and_then(Value::as_str).map(bare) {
        Some("plain_message") => {
            only(fields, &["type", "contents", "width"], "plain_message")?;
            text(
                fields.get("contents").ok_or("contents requerido")?,
                "contents",
            )?;
            integer(fields, "width", 1, 1024)
        }
        _ => Err("body: solo se admite minecraft:plain_message".into()),
    }
}

fn action_button(value: &Value, references: &mut Vec<String>) -> Result<()> {
    let fields = object(value, "botón")?;
    only(fields, &["label", "tooltip", "width", "action"], "botón")?;
    text(fields.get("label").ok_or("label requerido")?, "label")?;
    optional_text(fields, "tooltip")?;
    integer(fields, "width", 1, 1024)?;
    let Some(action) = fields.get("action") else {
        return Ok(());
    };
    let action = object(action, "action")?;
    let kind = action
        .get("type")
        .and_then(Value::as_str)
        .map(bare)
        .ok_or("action: type requerido")?;
    let field = match kind {
        "show_dialog" => "dialog",
        "open_url" => "url",
        "run_command" | "suggest_command" => "command",
        "copy_to_clipboard" => "value",
        "change_page" => "page",
        _ => return Err(format!("acción {kind} fuera del contrato").into()),
    };
    only(action, &["type", field], kind)?;
    let argument = action
        .get(field)
        .ok_or_else(|| format!("{kind}: {field} requerido"))?;
    match (kind, argument) {
        ("show_dialog", Value::Object(_)) => dialog(argument, references),
        ("show_dialog", id) => reference(id, references, false),
        ("change_page", page) if page.as_i64().is_some_and(|page| page >= 1) => Ok(()),
        ("change_page", _) => Err("change_page: page debe ser un entero positivo".into()),
        (_, Value::String(_)) => Ok(()),
        _ => Err(format!("{kind}: {field} debe ser texto").into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_original_list_and_navigation_dialogs_with_their_references() {
        let list = br#"{"type":"minecraft:dialog_list","external_title":"",
            "title":{"translate":"backrooms.wiki.objects.void_stone"},
            "body":{"type":"minecraft:plain_message","contents":{"translate":"x.description"}},
            "inputs":[],"can_close_with_escape":true,"pause":true,"after_action":"close",
            "exit_action":{"label":{"translate":"backrooms.wiki.close"}},"dialogs":[]}"#;
        let parsed = FabricDialog::parse("backrooms", list).unwrap();
        assert!(parsed.references.is_empty());
        assert_eq!(parsed.definition["type"], "minecraft:dialog_list");

        let menu = br##"{"type":"minecraft:multi_action","title":"Wiki","columns":1,
            "actions":[{"label":"Levels","action":{"type":"minecraft:show_dialog",
                "dialog":"backrooms:wiki/levels"}},
              {"label":"Inline","action":{"type":"show_dialog","dialog":{
                "type":"minecraft:dialog_list","title":"x","dialogs":"#example:pages"}}}]}"##;
        let parsed = FabricDialog::parse("backrooms", menu).unwrap();
        assert_eq!(
            parsed.references,
            ["backrooms:wiki/levels", "#example:pages"]
        );
        assert!(FabricDialog::parse("minecraft", menu).is_err());
    }

    #[test]
    fn rejects_contracts_the_host_does_not_reproduce() {
        for (invalid, expected) in [
            (r#"{"type":"minecraft:notice"}"#, "title"),
            (
                r#"{"type":"minecraft:custom","title":"x"}"#,
                "tipo de diálogo",
            ),
            (r#"{"type":"notice","title":"x","sound":"a"}"#, "sound"),
            (
                r#"{"type":"notice","title":"x","inputs":[{"type":"text"}]}"#,
                "inputs",
            ),
            (
                r#"{"type":"notice","title":"x","body":{"type":"item","item":"stone"}}"#,
                "body",
            ),
            (
                r#"{"type":"multi_action","title":"x","actions":[]}"#,
                "actions",
            ),
            (
                r#"{"type":"confirmation","title":"x","yes":{"label":"y"}}"#,
                "no requerido",
            ),
            (
                r#"{"type":"notice","title":"x","action":{"label":"a","action":{"type":"custom","id":"a:b"}}}"#,
                "custom",
            ),
            (
                r##"{"type":"dialog_list","title":"x","dialogs":["#tag:in_list"]}"##,
                "inválido",
            ),
            (r#"{"type":"notice","title":"x","pause":"yes"}"#, "pause"),
        ] {
            let error = FabricDialog::parse("example", invalid.as_bytes())
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(expected), "{invalid}: {error}");
        }
    }
}

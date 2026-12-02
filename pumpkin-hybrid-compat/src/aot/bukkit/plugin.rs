//! The descriptor of a Bukkit, Spigot or Paper plugin that runs compiled whole: `plugin.yml`
//! or `paper-plugin.yml`, read as Bukkit's `PluginDescriptionFile` reads it, and the order its
//! dependencies give.

use crate::Result;
use serde_json::Value;
use std::{collections::BTreeMap, io::Read, path::Path};

/// The `api-version` the server implements: Paper 26.3.
const SERVER_API: (u16, u16) = (26, 3);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginDescriptor {
    pub name: String,
    pub version: String,
    /// The binary name of the `JavaPlugin` subclass, with dots.
    pub main: String,
    pub api_version: Option<String>,
    pub depend: Vec<String>,
    pub softdepend: Vec<String>,
    pub loadbefore: Vec<String>,
    pub commands: Vec<CommandSpec>,
    pub permissions: Vec<PermissionSpec>,
    /// Whether it came from `paper-plugin.yml`.
    pub paper: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandSpec {
    pub name: String,
    pub description: String,
    pub usage: String,
    pub permission: Option<String>,
    pub permission_message: Option<String>,
    pub aliases: Vec<String>,
}

/// Who has a permission nobody set: Bukkit's `PermissionDefault`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionDefault {
    True,
    False,
    Op,
    NotOp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermissionSpec {
    pub name: String,
    pub default: PermissionDefault,
    /// Child permissions, set to the value when the parent is.
    pub children: Vec<(String, bool)>,
}

/// A scalar as Bukkit's `toString()` of what SnakeYAML read: `3.0` stays `3.0`.
fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}

/// A list, or a single name, as Bukkit's `makePluginNameList` takes both.
fn names(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(items)) => items.iter().filter_map(text).collect(),
        Some(other) => text(other).into_iter().collect(),
        None => Vec::new(),
    }
}

impl PermissionDefault {
    /// Bukkit's `PermissionDefault.getByName`.
    fn parse(value: &Value) -> Option<Self> {
        let name = text(value)?.to_lowercase().replace(['-', '_', ' '], "");
        Some(match name.as_str() {
            "true" | "t" | "yes" | "y" | "on" | "1" => Self::True,
            "false" | "f" | "no" | "n" | "off" | "0" => Self::False,
            "op" | "isop" | "operator" | "isoperator" | "admin" | "isadmin" => Self::Op,
            "!op" | "notop" | "!operator" | "notoperator" | "!admin" | "notadmin" => Self::NotOp,
            _ => return None,
        })
    }

    pub fn grants(self, op: bool) -> bool {
        match self {
            Self::True => true,
            Self::False => false,
            Self::Op => op,
            Self::NotOp => !op,
        }
    }
}

impl PluginDescriptor {
    pub fn parse(source: &str, paper: bool) -> Result<Self> {
        let root: Value = serde_saphyr::from_str(source)
            .map_err(|error| format!("plugin.yml: {error}"))?;
        let field = |key: &str| root.get(key);
        let required = |key: &str| {
            field(key)
                .and_then(text)
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| format!("plugin.yml: falta {key}"))
        };
        let name = required("name")?;
        if !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.' | b' '))
        {
            return Err(format!("plugin.yml: nombre {name} no válido").into());
        }
        let main = required("main")?;
        if main.starts_with("org.bukkit.") {
            return Err("plugin.yml: main no puede estar en org.bukkit".into());
        }
        let api_version = field("api-version").and_then(text);
        if let Some(api) = &api_version {
            let mut parts = api.split('.').map(|part| part.parse::<u16>().ok());
            let (Some(Some(major)), minor) = (parts.next(), parts.next()) else {
                return Err(format!("plugin.yml: api-version {api} no válida").into());
            };
            let minor = minor.flatten().unwrap_or(0);
            if (major, minor) > SERVER_API {
                return Err(format!(
                    "plugin.yml: api-version {api} es posterior a la del servidor ({}.{})",
                    SERVER_API.0, SERVER_API.1
                )
                .into());
            }
        }
        // Paper's descriptor lists its dependencies as a map by phase; the server phase's
        // `required` ones are hard, the rest soft, and `load: BEFORE` makes it load first.
        let (mut depend, mut softdepend, mut loadbefore) = (
            names(field("depend")),
            names(field("softdepend")),
            names(field("loadbefore")),
        );
        if paper {
            if field("bootstrapper").is_some() || field("loader").is_some() {
                return Err(format!(
                    "{name}: bootstrapper y loader de Paper sin soporte"
                )
                .into());
            }
            if let Some(Value::Object(server)) = field("dependencies").and_then(|map| map.get("server")) {
                for (other, settings) in server {
                    if settings.get("required").and_then(Value::as_bool).unwrap_or(true) {
                        depend.push(other.clone());
                    } else {
                        softdepend.push(other.clone());
                    }
                    if settings.get("load").and_then(Value::as_str) == Some("AFTER") {
                        loadbefore.push(other.clone());
                    }
                }
            }
        }
        let commands = match field("commands") {
            Some(Value::Object(commands)) => commands
                .iter()
                .map(|(command, settings)| CommandSpec {
                    name: command.clone(),
                    description: settings.get("description").and_then(text).unwrap_or_default(),
                    usage: settings
                        .get("usage")
                        .and_then(text)
                        .unwrap_or_else(|| format!("/{command}")),
                    permission: settings.get("permission").and_then(text),
                    permission_message: settings.get("permission-message").and_then(text),
                    aliases: names(settings.get("aliases")),
                })
                .collect(),
            _ => Vec::new(),
        };
        let permissions = match field("permissions") {
            Some(Value::Object(permissions)) => permissions
                .iter()
                .map(|(permission, settings)| PermissionSpec {
                    name: permission.clone(),
                    default: settings
                        .get("default")
                        .and_then(PermissionDefault::parse)
                        .unwrap_or(PermissionDefault::Op),
                    children: match settings.get("children") {
                        Some(Value::Object(children)) => children
                            .iter()
                            .map(|(child, value)| (child.clone(), value.as_bool().unwrap_or(true)))
                            .collect(),
                        Some(Value::Array(children)) => children
                            .iter()
                            .filter_map(text)
                            .map(|child| (child, true))
                            .collect(),
                        _ => Vec::new(),
                    },
                })
                .collect(),
            _ => Vec::new(),
        };
        Ok(Self {
            version: required("version")?,
            name,
            main,
            api_version,
            depend,
            softdepend,
            loadbefore,
            commands,
            permissions,
            paper,
        })
    }

    /// The descriptor of a plugin JAR: `paper-plugin.yml` before `plugin.yml`, as Paper.
    pub fn read(jar: &Path) -> Result<Self> {
        let mut archive = zip::ZipArchive::new(std::fs::File::open(jar)?)?;
        for (entry, paper) in [("paper-plugin.yml", true), ("plugin.yml", false)] {
            let Ok(mut file) = archive.by_name(entry) else {
                continue;
            };
            let mut source = String::new();
            file.read_to_string(&mut source)?;
            return Self::parse(&source, paper)
                .map_err(|error| format!("{}: {error}", jar.display()).into());
        }
        Err(format!("{}: sin plugin.yml", jar.display()).into())
    }
}

/// A file of the plugin's JAR, as `getResource` reads it.
pub fn plugin_resource(jar: &Path, name: &str) -> Option<Vec<u8>> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(jar).ok()?).ok()?;
    let mut entry = archive.by_name(name).ok()?;
    let mut bytes = Vec::new();
    entry.read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// The order the server enables plugins in: each after those it depends on, softly or not, and
/// before those it names in `loadbefore`; otherwise in the order given. A missing hard
/// dependency or a cycle is an error naming the plugin.
pub fn load_order(plugins: &[PluginDescriptor]) -> Result<Vec<usize>> {
    let index: BTreeMap<String, usize> = plugins
        .iter()
        .enumerate()
        .map(|(at, plugin)| (plugin.name.to_lowercase(), at))
        .collect();
    let mut after: Vec<Vec<usize>> = vec![Vec::new(); plugins.len()];
    for (at, plugin) in plugins.iter().enumerate() {
        for name in &plugin.depend {
            let Some(&other) = index.get(&name.to_lowercase()) else {
                return Err(format!("{}: falta la dependencia {name}", plugin.name).into());
            };
            after[at].push(other);
        }
        for name in &plugin.softdepend {
            if let Some(&other) = index.get(&name.to_lowercase()) {
                after[at].push(other);
            }
        }
        for name in &plugin.loadbefore {
            if let Some(&other) = index.get(&name.to_lowercase()) {
                after[other].push(at);
            }
        }
    }
    let mut order = Vec::new();
    let mut done = vec![false; plugins.len()];
    while order.len() < plugins.len() {
        let Some(next) = (0..plugins.len())
            .find(|&at| !done[at] && after[at].iter().all(|&other| done[other]))
        else {
            let stuck = (0..plugins.len()).find(|&at| !done[at]).unwrap_or_default();
            return Err(format!("{}: dependencias circulares", plugins[stuck].name).into());
        };
        done[next] = true;
        order.push(next);
    }
    Ok(order)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_bukkit_descriptors_and_orders_by_dependencies() {
        let warps = PluginDescriptor::parse(
            "name: BetterWarps\nmain: a.B\nversion: 3.0\ncommands:\n  warp:\n    permission: bw.use\n    aliases: [w]\npermissions:\n  bw.use:\n    default: op\n    children:\n      bw.see: true\n",
            false,
        )
        .unwrap();
        assert_eq!(warps.version, "3.0");
        assert_eq!(warps.commands[0].usage, "/warp");
        assert_eq!(warps.commands[0].aliases, ["w"]);
        assert_eq!(warps.permissions[0].default, PermissionDefault::Op);
        assert_eq!(warps.permissions[0].children, [("bw.see".to_owned(), true)]);
        let addon = PluginDescriptor::parse("name: Addon\nmain: c.D\nversion: '1'\napi-version: '1.20'\ndepend: BetterWarps\n", false).unwrap();
        assert_eq!(load_order(&[addon.clone(), warps.clone()]).unwrap(), [1, 0]);
        assert!(load_order(&[addon]).unwrap_err().to_string().contains("falta la dependencia BetterWarps"));
        assert!(PluginDescriptor::parse("name: A\nmain: a.B\nversion: '1'\napi-version: '27.1'\n", false).is_err());
        assert!(PluginDescriptor::parse("name: A\nmain: a.B\nversion: '1'\napi-version: '26.2'\n", false).is_ok());
    }
}

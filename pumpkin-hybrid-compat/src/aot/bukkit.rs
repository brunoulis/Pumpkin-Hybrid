mod announcement;
mod plugin;
mod yaml;

pub use announcement::BukkitAnnouncement;
pub use yaml::{Comments as YamlComments, Yaml as BukkitYaml, java_double};
pub use plugin::{CommandSpec, PermissionDefault, PermissionSpec, PluginDescriptor, load_order as bukkit_load_order, plugin_resource};

use super::{
    bytecode::{code_body, matches_member, read_entry},
    native, prepare_cached,
};
use crate::{Result, jar_reader::JarReader};
use cafebabe::{
    ClassAccessFlags, ClassFile, MethodAccessFlags, MethodInfo,
    attributes::{AnnotationElementValue, AttributeData},
    bytecode::Opcode,
    constant_pool::{LiteralConstant, Loadable, MemberRef},
};
use serde::Deserialize;
use std::{
    cell::OnceCell,
    io::{Read, Seek},
    path::{Path, PathBuf},
};

const JAVA_PLUGIN: &str = "org/bukkit/plugin/java/JavaPlugin";
const JOIN_SYMBOL: &str = "pumpkin_aot_bukkit_join";
const QUIT_SYMBOL: &str = "pumpkin_aot_bukkit_quit";

#[derive(Clone, Copy)]
pub enum BukkitEvent {
    Join,
    Quit,
}

impl BukkitEvent {
    const fn index(self) -> usize {
        match self {
            Self::Join => 0,
            Self::Quit => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BukkitPriority {
    Normal,
    Highest,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct BukkitDescriptor {
    pub name: String,
    pub version: String,
    main: String,
    api_version: String,
    #[serde(default)]
    pub description: String,
    author: Option<String>,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(rename = "folia-supported")]
    _folia_supported: Option<bool>,
    #[serde(rename = "website")]
    _website: Option<String>,
    /// Bukkit's log prefix: only changes how the plugin's logger names it.
    #[serde(rename = "prefix")]
    _prefix: Option<String>,
    #[serde(rename = "contributors", default)]
    _contributors: Vec<String>,
    // shortcut: soft dependencies are only ordering hints for plugins that are present; none of
    // the profile's plugins can be one, so the list is read and ignored. Order loads by it when a
    // second translated plugin can be a soft dependency.
    #[serde(rename = "softdepend", default)]
    _softdepend: Vec<String>,
}

impl BukkitDescriptor {
    fn parse(bytes: &[u8]) -> Result<Self> {
        let mut descriptor: Self = serde_saphyr::from_str(std::str::from_utf8(bytes)?)
            .map_err(|error| format!("plugin.yml: {error}"))?;
        let mut fields = descriptor.api_version.split('.');
        let api = [
            fields.next().and_then(|field| field.parse::<u16>().ok()),
            fields.next().and_then(|field| field.parse::<u16>().ok()),
            fields.next().unwrap_or("0").parse::<u16>().ok(),
        ];
        let compatible = match api {
            [Some(1), Some(minor), Some(patch)] => {
                (13, 0) <= (minor, patch) && (minor, patch) <= (21, 11)
            }
            [Some(26), Some(minor), Some(patch)] => {
                (1, 0) <= (minor, patch) && (minor, patch) <= (3, 0)
            }
            _ => false,
        };
        if !compatible || fields.next().is_some() {
            return Err(format!(
                "plugin.yml: api-version {} fuera del perfil",
                descriptor.api_version
            )
            .into());
        }
        let identifier = |byte: u8| byte.is_ascii_alphabetic() || matches!(byte, b'_' | b'$');
        if !descriptor.main.split('.').all(|part| {
            let mut chars = part.bytes();
            chars.next().is_some_and(identifier)
                && chars.all(|byte| identifier(byte) || byte.is_ascii_digit())
        }) {
            return Err("plugin.yml: main debe ser un nombre binario Java".into());
        }
        if descriptor.name.is_empty()
            || !descriptor
                .name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
            || descriptor.version.trim().is_empty()
        {
            return Err("plugin.yml: name o version fuera del perfil".into());
        }
        if let Some(author) = descriptor.author.take() {
            descriptor.authors.insert(0, author);
        }
        Ok(descriptor)
    }
}

pub struct PreparedBukkit {
    callbacks: Callbacks,
    translation: Translation,
    pub descriptor: BukkitDescriptor,
    pub module: PathBuf,
    pub cache_hit: bool,
}

impl PreparedBukkit {
    pub fn priority(&self, event: BukkitEvent) -> BukkitPriority {
        self.translation.events[event.index()].0
    }

    pub fn enable_log(&self) -> Option<&str> {
        self.translation.enable_log.as_deref()
    }

    pub fn disable_log(&self) -> Option<&str> {
        self.translation.disable_log.as_deref()
    }

    pub fn announcement(&self, event: BukkitEvent, username: &str) -> Result<BukkitAnnouncement> {
        let callback = match event {
            BukkitEvent::Join => self.callbacks.join,
            BukkitEvent::Quit => self.callbacks.quit,
        };
        announcement::invoke(callback, username)
    }

    pub fn suppresses(&self, event: BukkitEvent) -> Result<bool> {
        Ok(matches!(
            self.announcement(event, "")?,
            BukkitAnnouncement::Suppress
        ))
    }
}

struct Callbacks {
    join: announcement::Callback,
    quit: announcement::Callback,
    _library: libloading::Library,
}

impl Callbacks {
    fn load(path: &Path) -> Result<Self> {
        let library = native::load_library(path)?;
        // SAFETY: prepare_bukkit emits both symbols with the Callback signature.
        let (join, quit) = unsafe {
            (
                *library.get::<announcement::Callback>(JOIN_SYMBOL.as_bytes())?,
                *library.get::<announcement::Callback>(QUIT_SYMBOL.as_bytes())?,
            )
        };
        Ok(Self {
            join,
            quit,
            _library: library,
        })
    }
}

pub fn prepare_bukkit(jar: &Path, cache: &Path) -> Result<PreparedBukkit> {
    let verified = OnceCell::new();
    let (callbacks, module, cache_hit) = prepare_cached(
        jar,
        cache,
        concat!(
            include_str!("bukkit.rs"),
            include_str!("bukkit/announcement.rs")
        )
        .as_bytes(),
        |archive, _| {
            verified
                .set(read_plugin(archive)?)
                .map_err(|_| "El descriptor Bukkit ya se leyó")?;
            Ok(Vec::new())
        },
        |_, target| {
            let [(_, join), (_, quit)] = &verified.get().expect("verified descriptor").1.events;
            let mut object = native::new_module(target)?;
            announcement::emit(&mut object, JOIN_SYMBOL, join)?;
            announcement::emit(&mut object, QUIT_SYMBOL, quit)?;
            Ok(object.finish().emit()?)
        },
        |path, _| Callbacks::load(path),
    )?;
    let (descriptor, translation) = verified.into_inner().expect("verified descriptor");
    Ok(PreparedBukkit {
        callbacks,
        translation,
        descriptor,
        module,
        cache_hit,
    })
}

/// Verifies that the descriptor, lifecycle and callbacks can be translated.
/// This performs no native compilation and does not create a cache.
pub fn inspect_bukkit(jar: &Path) -> Result<BukkitDescriptor> {
    let (descriptor, _) = read_plugin(JarReader::open(jar)?)?;
    Ok(descriptor)
}

fn read_plugin(jar: impl Read + Seek) -> Result<(BukkitDescriptor, Translation)> {
    let mut archive = zip::ZipArchive::new(jar)?;
    if archive.file_names().any(|name| name == "paper-plugin.yml") {
        return Err("El perfil Bukkit AOT no admite paper-plugin.yml".into());
    }
    let plugin = BukkitDescriptor::parse(&read_entry(&mut archive, "plugin.yml", 4096)?)?;
    let class = plugin.main.replace('.', "/");
    let entry = format!("{class}.class");
    if archive
        .file_names()
        .any(|name| name.ends_with(".class") && name != entry)
    {
        return Err(format!("{class}: el perfil de anuncios admite una sola clase").into());
    }
    let bytes = read_entry(&mut archive, &entry, 64 * 1024)?;
    let parsed = cafebabe::parse_class(&bytes)?;
    if *parsed.this_class != class {
        return Err(format!("plugin.yml: {entry} contiene otra clase").into());
    }
    Ok((plugin, translate(&parsed)?))
}

struct Translation {
    events: [(BukkitPriority, announcement::Effect); 2],
    enable_log: Option<String>,
    disable_log: Option<String>,
}

fn translate(class: &ClassFile<'_>) -> Result<Translation> {
    let expected_flags = ClassAccessFlags::PUBLIC | ClassAccessFlags::SUPER;
    if !(52..=69).contains(&class.major_version)
        || class.minor_version != 0
        || class.access_flags.difference(ClassAccessFlags::FINAL) != expected_flags
        || class.super_class.as_deref() != Some(JAVA_PLUGIN)
        || class.interfaces.len() != 1
        || &*class.interfaces[0] != "org/bukkit/event/Listener"
        || !class.fields.is_empty()
        || class.methods.len() != 5
    {
        return Err(format!("{}: clase fuera del perfil Bukkit AOT", class.this_class).into());
    }
    let (enable_log, disable_log) = verify_lifecycle(class)?;
    Ok(Translation {
        events: [
            translate_event(class, "PlayerJoinEvent", "setJoinMessage")?,
            translate_event(class, "PlayerQuitEvent", "setQuitMessage")?,
        ],
        enable_log,
        disable_log,
    })
}

fn method<'a, 'bytes>(
    class: &'a ClassFile<'bytes>,
    name: &str,
    descriptor: &str,
) -> Result<&'a MethodInfo<'bytes>> {
    class
        .methods
        .iter()
        .find(|method| {
            method.name == name
                && method.descriptor.to_string() == descriptor
                && method.access_flags == MethodAccessFlags::PUBLIC
        })
        .ok_or_else(|| {
            format!(
                "{}: falta el método público {name}{descriptor}",
                class.this_class
            )
            .into()
        })
}

fn instructions<'a, 'bytes>(
    class: &str,
    method: &'a MethodInfo<'bytes>,
    stack: u16,
    locals: u16,
) -> Result<&'a [(usize, Opcode<'bytes>)]> {
    let body = code_body(method).map_err(|error| format!("{class}.{}: {error}", method.name))?;
    if body.max_stack < stack || body.max_locals < locals {
        return Err(format!(
            "{class}.{}: pila o variables locales insuficientes",
            method.name
        )
        .into());
    }
    body.bytecode
        .as_ref()
        .map(|code| code.opcodes.as_slice())
        .ok_or_else(|| format!("{class}.{}: falta el bytecode", method.name).into())
}

fn call(member: &MemberRef<'_>, class: &str, name: &str, signature: &str) -> bool {
    matches_member(member, class, signature) && member.name_and_type.name == name
}

fn verify_lifecycle(class: &ClassFile<'_>) -> Result<(Option<String>, Option<String>)> {
    use Opcode::{Aload, Invokeinterface, Invokespecial, Invokestatic, Invokevirtual, Return};

    let owner = class.this_class.as_ref();
    let constructor = instructions(owner, method(class, "<init>", "()V")?, 1, 1)?;
    match constructor {
        [(_, Aload(0)), (_, Invokespecial(init)), (_, Return)]
            if call(init, JAVA_PLUGIN, "<init>", "()V") => {}
        _ => return Err(format!("{owner}.<init>: inicialización fuera del perfil").into()),
    }

    let enable = instructions(owner, method(class, "onEnable", "()V")?, 3, 1)?;
    const PLUGIN_MANAGER: &str = "org/bukkit/plugin/PluginManager";
    let enable_log = match enable {
        [
            (_, Aload(0)),
            (_, Invokevirtual(server)),
            (_, Invokeinterface(manager, 1)),
            (_, Aload(0)),
            (_, Aload(0)),
            (_, Invokeinterface(register, 3)),
            tail @ ..,
        ] if call(server, owner, "getServer", "()Lorg/bukkit/Server;")
            && call(
                manager,
                "org/bukkit/Server",
                "getPluginManager",
                "()Lorg/bukkit/plugin/PluginManager;",
            )
            && call(
                register,
                PLUGIN_MANAGER,
                "registerEvents",
                "(Lorg/bukkit/event/Listener;Lorg/bukkit/plugin/Plugin;)V",
            ) =>
        {
            lifecycle_log(owner, "onEnable", tail)?
        }
        _ => return Err(format!("{owner}.onEnable: registro fuera del perfil").into()),
    };

    let disable_method = method(class, "onDisable", "()V")?;
    let disable = instructions(owner, disable_method, 0, 1)?;
    let disable_log = match disable {
        [(_, Aload(0)), (_, Invokestatic(unregister)), (_, Return)]
            if code_body(disable_method)?.max_stack >= 1
                && call(
                    unregister,
                    "org/bukkit/event/HandlerList",
                    "unregisterAll",
                    "(Lorg/bukkit/plugin/Plugin;)V",
                ) =>
        {
            None
        }
        _ => {
            let log = lifecycle_log(owner, "onDisable", disable)?;
            if log.is_some() && code_body(disable_method)?.max_stack < 2 {
                return Err(
                    format!("{owner}.onDisable: pila insuficiente para Logger.info").into(),
                );
            }
            log
        }
    };
    Ok((enable_log, disable_log))
}

fn lifecycle_log(
    owner: &str,
    method: &str,
    code: &[(usize, Opcode<'_>)],
) -> Result<Option<String>> {
    use Opcode::{Aload, Invokevirtual, Ldc, LdcW, Return};
    match code {
        [(_, Return)] => Ok(None),
        [
            (_, Aload(0)),
            (_, Invokevirtual(logger)),
            (
                _,
                Ldc(Loadable::LiteralConstant(LiteralConstant::String(message)))
                | LdcW(Loadable::LiteralConstant(LiteralConstant::String(message))),
            ),
            (_, Invokevirtual(info)),
            (_, Return),
        ] if call(logger, owner, "getLogger", "()Ljava/util/logging/Logger;")
            && call(
                info,
                "java/util/logging/Logger",
                "info",
                "(Ljava/lang/String;)V",
            ) =>
        {
            Ok(Some(message.to_string()))
        }
        _ => Err(format!("{owner}.{method}: efecto de ciclo de vida fuera del perfil").into()),
    }
}

fn translate_event(
    class: &ClassFile<'_>,
    event: &str,
    setter: &str,
) -> Result<(BukkitPriority, announcement::Effect)> {
    let owner = format!("org/bukkit/event/player/{event}");
    let signature = format!("(L{owner};)V");
    let class_name = class.this_class.as_ref();
    let mut methods = class.methods.iter().filter(|method| {
        method.descriptor.to_string() == signature
            && method.access_flags == MethodAccessFlags::PUBLIC
    });
    let method = methods
        .next()
        .filter(|_| methods.next().is_none())
        .ok_or_else(|| format!("{class_name}: se esperaba un callback público {signature}"))?;
    let name = &method.name;
    let annotations: Vec<_> = method
        .attributes
        .iter()
        .filter_map(|attribute| match &attribute.data {
            AttributeData::RuntimeVisibleAnnotations(annotations) => Some(annotations.as_slice()),
            _ => None,
        })
        .collect();
    let priority = match annotations.as_slice() {
        [[annotation]]
            if annotation.type_descriptor.to_string() == "Lorg/bukkit/event/EventHandler;" =>
        {
            match annotation.elements.as_slice() {
                [] => BukkitPriority::Normal,
                [element] if element.name == "priority" => match &element.value {
                    AnnotationElementValue::EnumConstant {
                        type_name,
                        const_name,
                    } if type_name.to_string() == "Lorg/bukkit/event/EventPriority;"
                        && const_name == "HIGHEST" =>
                    {
                        BukkitPriority::Highest
                    }
                    AnnotationElementValue::EnumConstant {
                        type_name,
                        const_name,
                    } if type_name.to_string() == "Lorg/bukkit/event/EventPriority;"
                        && const_name == "NORMAL" =>
                    {
                        BukkitPriority::Normal
                    }
                    _ => {
                        return Err(format!(
                            "{class_name}.{name}: prioridad Bukkit fuera del perfil"
                        )
                        .into());
                    }
                },
                _ => {
                    return Err(
                        format!("{class_name}.{name}: anotación Bukkit fuera del perfil").into(),
                    );
                }
            }
        }
        _ => return Err(format!("{class_name}.{name}: falta @EventHandler").into()),
    };

    let body = code_body(method)?;
    let code = instructions(class_name, method, 0, 2)?;
    let effect = announcement::effect(class, &owner, setter, code, body.max_stack, |offset| {
        format!("{class_name}.{name}{signature}, bytecode @{offset}: cuerpo fuera del perfil")
    })?;
    Ok((priority, effect))
}

#[cfg(test)]
mod descriptor_tests {
    use super::BukkitDescriptor;

    #[test]
    fn descriptors_accept_bukkit_metadata_but_not_unhandled_features() {
        let base = "name: CommandWhitelist\nprefix: CommandWhitelist\nversion: 2.13.1\napi-version: 1.13\nmain: eu.endermite.Main\nauthors: [YouHaveTrouble]\ncontributors: [someone]\nfolia-supported: true\nsoftdepend:\n  - ProtocolLib\n";
        let descriptor = BukkitDescriptor::parse(base.as_bytes()).unwrap();
        assert_eq!(descriptor.name, "CommandWhitelist");
        let commands = format!("{base}commands:\n  cw:\n    usage: /cw\n");
        assert!(BukkitDescriptor::parse(commands.as_bytes()).is_err());
    }
}

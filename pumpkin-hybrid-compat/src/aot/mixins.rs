use super::bytecode;
use crate::{Result, jar_reader::read_fabric_metadata};
use cafebabe::{
    ClassFile,
    attributes::{AnnotationElementValue, AttributeData},
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Read, Seek},
};
use zip::ZipArchive;

pub(super) const FABRIC_METADATA: &str = "fabric.mod.json";
pub(super) const NEOFORGE_METADATA: &str = "META-INF/neoforge.mods.toml";
const MAX_METADATA: u64 = 128 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    schema_version: u32,
    id: String,
    version: String,
    #[serde(default)]
    environment: String,
    #[serde(default)]
    mixins: Vec<Declaration>,
    #[serde(default)]
    depends: BTreeMap<String, serde_json::Value>,
}

enum Environment {
    Both,
    Server,
    Client,
}

impl Environment {
    fn parse(text: &str) -> Result<Self> {
        match text.to_ascii_lowercase().as_str() {
            "" | "*" => Ok(Self::Both),
            "server" => Ok(Self::Server),
            "client" => Ok(Self::Client),
            _ => Err(format!("entorno Fabric desconocido {text:?}").into()),
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Declaration {
    Path(String),
    WithEnvironment {
        config: String,
        #[serde(default)]
        environment: String,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Config {
    pub required: bool,
    pub min_version: String,
    pub package: String,
    pub compatibility_level: String,
    pub refmap: Option<String>,
    pub injectors: Injectors,
    #[serde(default)]
    mixins: Vec<String>,
    #[serde(default)]
    server: Vec<String>,
    #[serde(default)]
    client: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Injectors {
    pub default_require: u32,
}

pub(super) struct ServerConfig {
    pub path: String,
    pub options: Config,
    pub classes: Vec<String>,
}

pub(super) fn fabric_server_configs(
    archive: &mut ZipArchive<impl Read + Seek>,
    id: &str,
    version: &str,
    minecraft: &str,
) -> Result<Vec<ServerConfig>> {
    let meta: Metadata = read_fabric_metadata(archive)?;
    if meta.schema_version != 1 || meta.id != id || meta.version != version {
        return Err(
            format!("{FABRIC_METADATA}: se esperaba {id} {version} con schemaVersion 1").into(),
        );
    }
    let environment = Environment::parse(&meta.environment)
        .map_err(|error| format!("{FABRIC_METADATA}: {error}"))?;
    if matches!(environment, Environment::Client) {
        return Err(format!("{FABRIC_METADATA}: {id} se declara solo para cliente").into());
    }
    if meta
        .depends
        .get("minecraft")
        .and_then(serde_json::Value::as_str)
        != Some(minecraft)
    {
        return Err(format!(
            "{FABRIC_METADATA}: {id} debe declarar depends.minecraft = {minecraft:?} para este perfil"
        )
        .into());
    }

    let mut declared_paths = Vec::new();
    for declaration in meta.mixins {
        let path = match declaration {
            Declaration::Path(path) => path,
            Declaration::WithEnvironment {
                config,
                environment,
            } => {
                let environment = Environment::parse(&environment)
                    .map_err(|error| format!("{FABRIC_METADATA}: {config}: {error}"))?;
                if matches!(environment, Environment::Client) {
                    continue;
                }
                config
            }
        };
        declared_paths.push(path);
    }
    read_server_configs(archive, FABRIC_METADATA, declared_paths)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NeoForgeMetadata {
    mod_loader: String,
    loader_version: String,
    mods: Vec<NeoForgeMod>,
    mixins: Vec<NeoForgeMixin>,
    dependencies: BTreeMap<String, Vec<NeoForgeDependency>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NeoForgeMod {
    mod_id: String,
    version: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NeoForgeMixin {
    config: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NeoForgeDependency {
    mod_id: String,
    #[serde(rename = "type")]
    kind: String,
    version_range: String,
    ordering: String,
    side: String,
}

pub(super) fn neoforge_clumps_configs(
    archive: &mut ZipArchive<impl Read + Seek>,
) -> Result<Vec<ServerConfig>> {
    let metadata = bytecode::read_entry(archive, NEOFORGE_METADATA, MAX_METADATA)?;
    let metadata: NeoForgeMetadata = toml::from_str(std::str::from_utf8(&metadata)?)?;
    if metadata.mod_loader != "javafml"
        || metadata.loader_version != "[4,)"
        || !matches!(metadata.mods.as_slice(), [module]
            if module.mod_id == "clumps" && module.version == "26.3.2")
    {
        return Err(
            format!("{NEOFORGE_METADATA}: se esperaba Clumps 26.3.2 para JavaFML [4,)").into(),
        );
    }
    let requirements = metadata
        .dependencies
        .get("clumps")
        .ok_or_else(|| format!("{NEOFORGE_METADATA}: falta dependencies.clumps"))?;
    if metadata.dependencies.len() != 1
        || requirements.len() != 2
        || ![("neoforge", "[4,)"), ("minecraft", "[26.3]")]
            .into_iter()
            .all(|(id, range)| {
                requirements.iter().any(|requirement| {
                    requirement.mod_id == id
                        && requirement.version_range == range
                        && requirement.kind == "required"
                        && requirement.ordering == "NONE"
                        && requirement.side == "BOTH"
                })
            })
    {
        return Err(
            format!("{NEOFORGE_METADATA}: dependencias fuera del perfil NeoForge 26.3").into(),
        );
    }
    read_server_configs(
        archive,
        NEOFORGE_METADATA,
        metadata.mixins.into_iter().map(|entry| entry.config),
    )
}

fn read_server_configs(
    archive: &mut ZipArchive<impl Read + Seek>,
    metadata: &str,
    declared_paths: impl IntoIterator<Item = String>,
) -> Result<Vec<ServerConfig>> {
    let mut paths = BTreeSet::new();
    let mut classes = BTreeSet::new();
    let mut configs = Vec::new();
    for path in declared_paths {
        if !resource_path(&path) || !paths.insert(path.clone()) {
            return Err(format!("{metadata}: recurso Mixin inválido o duplicado {path:?}").into());
        }
        let options: Config = read_json(archive, &path)?;
        if !java_name(&options.package) {
            return Err(format!("{path}: paquete Mixin inválido {:?}", options.package).into());
        }
        if options.client.iter().any(|name| !java_name(name)) {
            return Err(format!("{path}: nombre de Mixin de cliente inválido").into());
        }
        let mut active = Vec::new();
        for name in options.mixins.iter().chain(&options.server) {
            if !java_name(name) {
                return Err(format!("{path}: nombre de Mixin inválido {name:?}").into());
            }
            let class = format!("{}.{}", options.package, name).replace('.', "/");
            if !classes.insert(class.clone()) {
                return Err(format!("{path}: Mixin de servidor duplicado {class}").into());
            }
            active.push(class);
        }
        configs.push(ServerConfig {
            path,
            options,
            classes: active,
        });
    }
    Ok(configs)
}

fn resource_path(path: &str) -> bool {
    path.ends_with(".json")
        && path.split('/').all(|part| {
            !matches!(part, "" | "." | "..")
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
        })
}

fn java_name(name: &str) -> bool {
    name.split('.').all(|segment| {
        let mut bytes = segment.bytes();
        bytes
            .next()
            .is_some_and(|byte| byte.is_ascii_alphabetic() || matches!(byte, b'_' | b'$'))
            && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$'))
    })
}

fn read_json<T: serde::de::DeserializeOwned>(
    archive: &mut ZipArchive<impl Read + Seek>,
    path: &str,
) -> Result<T> {
    let data = bytecode::read_entry(archive, path, MAX_METADATA)
        .map_err(|error| format!("{path}: {error}"))?;
    serde_json::from_slice(&data).map_err(|error| format!("{path}: {error}").into())
}

pub(super) fn check_named_target(class: &ClassFile<'_>, name: &str, target: &str) -> Result<()> {
    let mut mixins = class
        .attributes
        .iter()
        .filter_map(|attribute| match &attribute.data {
            AttributeData::RuntimeInvisibleAnnotations(annotations) => Some(annotations),
            _ => None,
        })
        .flatten()
        .filter(|annotation| {
            annotation.type_descriptor.to_string() == "Lorg/spongepowered/asm/mixin/Mixin;"
        });
    let reject = || format!("{name}: se esperaba un @Mixin dirigido a {target}");
    let mixin = mixins.next().ok_or_else(reject)?;
    if &*class.this_class != name || mixins.next().is_some() {
        return Err(reject().into());
    }
    let mut target_values = mixin
        .elements
        .iter()
        .filter(|element| element.name == "value");
    let Some(element) = target_values.next() else {
        return Err(reject().into());
    };
    if target_values.next().is_some()
        || mixin
            .elements
            .iter()
            .any(|element| element.name == "targets")
        || !matches!(&element.value, AnnotationElementValue::ArrayValue(values)
            if matches!(values.as_slice(), [AnnotationElementValue::ClassLiteral { class_name }]
                if *class_name == format!("L{target};")))
    {
        return Err(reject().into());
    }
    Ok(())
}

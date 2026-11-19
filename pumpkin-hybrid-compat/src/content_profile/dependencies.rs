use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Cursor, Read, Seek},
    path::Path,
};

use pumpkin_hybrid_compat::{Result, jar_reader::JarReader};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use zip::ZipArchive;

use super::{PROFILE, read_metadata};

mod version;

// These versions describe the contracts supplied by the native profile.
const BUILT_INS: [(&str, &str); 7] = [
    ("minecraft", "26.3"),
    ("fabricloader", "0.20.1"),
    ("java", "25"),
    ("fabric-api", "0.166.2+26.3"),
    ("fabric-transfer-api-v1", "8.0.27+c8357e785d"),
    ("fabric-resource-loader-v0", "3.3.27+4fc5413f5d"),
    ("fabric-command-api-v2", "3.1.2+fcdff87f5d"),
];

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Mod {
    pub id: String,
    pub version: String,
    #[serde(skip)]
    pub source: String,
    #[serde(skip)]
    embedded: Option<Embedded>,
    schema_version: u32,
    #[serde(default)]
    environment: String,
    #[serde(default)]
    provides: Vec<String>,
    #[serde(default)]
    depends: BTreeMap<String, Requirement>,
    #[serde(default)]
    breaks: BTreeMap<String, Requirement>,
    #[serde(default)]
    jars: Vec<NestedJar>,
}

#[derive(Debug)]
struct Embedded {
    depth: usize,
    sha256: [u8; 32],
}

#[derive(Debug, Deserialize)]
struct NestedJar {
    file: String,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Requirement {
    Single(String),
    AnyOf(Vec<String>),
}

impl Requirement {
    fn alternatives(&self) -> &[String] {
        match self {
            Self::Single(range) => std::slice::from_ref(range),
            Self::AnyOf(ranges) => ranges,
        }
    }

    fn matches(&self, actual: &str) -> Option<bool> {
        self.alternatives()
            .iter()
            .try_fold(false, |matched, range| {
                Some(version::matches(actual, range)? || matched)
            })
    }
}

pub(super) fn resolve<'a>(
    instance: &Path,
    paths: impl IntoIterator<Item = &'a Path>,
) -> Result<Vec<Mod>> {
    let mut mods = Vec::new();
    let mut budget = 64 * 1024 * 1024;
    for path in paths {
        let source = path.display().to_string();
        let file = JarReader::open(&instance.join(path))
            .map_err(|error| format!("{PROFILE}: {source}: {error}"))?;
        let archive =
            ZipArchive::new(file).map_err(|error| format!("{PROFILE}: {source}: {error}"))?;
        collect(archive, source, &mut mods, &mut budget, None)?;
    }

    // The same library can be embedded independently by several Fabric mods.
    let depth = |module: &Mod| module.embedded.as_ref().map_or(0, |jar| jar.depth);
    mods.sort_by(|left, right| {
        left.id
            .cmp(&right.id)
            .then_with(|| depth(left).cmp(&depth(right)))
            .then_with(|| left.source.cmp(&right.source))
    });
    mods.dedup_by(|left, right| {
        left.id == right.id
            && left
                .embedded
                .as_ref()
                .zip(right.embedded.as_ref())
                .is_some_and(|(left, right)| left.sha256 == right.sha256)
    });
    let mut providers = BUILT_INS
        .into_iter()
        .map(|(id, version)| (id, (version, "perfil nativo")))
        .collect::<BTreeMap<_, _>>();
    for module in &mods {
        for id in std::iter::once(&module.id).chain(&module.provides) {
            if let Some((_, source)) = providers.insert(id, (&module.version, &module.source)) {
                return Err(format!(
                    "{PROFILE}: {}: proveedor Fabric duplicado para {id} (también en {source})",
                    module.source
                )
                .into());
            }
        }
    }
    for module in &mods {
        for (required, requirement) in &module.depends {
            let range = requirement.alternatives().join(" o ");
            let (actual, source) = providers.get(required.as_str()).ok_or_else(|| {
                format!(
                    "{PROFILE}: {} ({}): falta {required} {range}",
                    module.source, module.id
                )
            })?;
            if !matches(module, required, requirement, actual)? {
                return Err(format!(
                    "{PROFILE}: {} ({}) requiere {required} {range}; disponible {actual} ({source})",
                    module.source, module.id
                )
                .into());
            }
        }
        for (other, requirement) in &module.breaks {
            let provider = providers.get(other.as_str());
            let present_version = provider.map_or("", |(version, _)| version);
            let conflict = matches(module, other, requirement, present_version)?;
            if let Some((actual, source)) = provider
                && conflict
            {
                return Err(format!(
                    "{PROFILE}: {} ({}): conflicto con {other} {actual} ({source})",
                    module.source, module.id
                )
                .into());
            }
        }
    }
    Ok(mods)
}

fn matches(module: &Mod, id: &str, requirement: &Requirement, actual: &str) -> Result<bool> {
    requirement.matches(actual).ok_or_else(|| {
        format!(
            "{PROFILE}: {} ({}): rango Fabric de {id} fuera del perfil: {:?}",
            module.source,
            module.id,
            requirement.alternatives()
        )
        .into()
    })
}

fn collect(
    mut archive: ZipArchive<impl Read + Seek>,
    source: String,
    mods: &mut Vec<Mod>,
    budget: &mut u64,
    embedded: Option<Embedded>,
) -> Result<()> {
    const MAX_DEPTH: usize = 8;
    const MAX_NESTED_SIZE: u64 = 32 * 1024 * 1024;
    let depth = embedded.as_ref().map_or(0, |jar| jar.depth);

    let mut module: Mod = read_metadata(&mut archive)
        .and_then(|bytes| Ok(serde_json::from_slice(&bytes)?))
        .map_err(|error| format!("{PROFILE}: {source}!/fabric.mod.json: {error}"))?;
    if module.schema_version != 1 {
        return Err(format!("{PROFILE}: {source}: schemaVersion Fabric fuera del perfil").into());
    }
    match module.environment.to_ascii_lowercase().as_str() {
        "client" if embedded.is_some() => return Ok(()),
        "client" => return Err(format!("{PROFILE}: {source}: mod solo para cliente").into()),
        "" | "*" | "server" => {}
        _ => {
            return Err(format!(
                "{PROFILE}: {source}: entorno Fabric desconocido {:?}",
                module.environment
            )
            .into());
        }
    }

    let mut entries = BTreeSet::new();
    for nested in std::mem::take(&mut module.jars) {
        let file = nested.file;
        let nested_source = format!("{source}!/{file}");
        if !file.ends_with(".jar")
            || file.contains('\\')
            || file.split('/').any(|part| matches!(part, "" | "." | ".."))
            || !entries.insert(file.clone())
        {
            return Err(
                format!("{PROFILE}: {nested_source}: ruta JAR inválida o duplicada").into(),
            );
        }
        let entry = archive
            .by_name(&file)
            .map_err(|error| format!("{PROFILE}: {nested_source}: {error}"))?;
        let limit = (*budget).min(MAX_NESTED_SIZE);
        if entry.size() > limit || depth >= MAX_DEPTH {
            return Err(
                format!("{PROFILE}: {nested_source}: límite de JAR anidados excedido").into(),
            );
        }
        let mut bytes = Vec::new();
        entry
            .take(limit + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| format!("{PROFILE}: {nested_source}: {error}"))?;
        if bytes.len() as u64 > limit {
            return Err(
                format!("{PROFILE}: {nested_source}: límite de JAR anidados excedido").into(),
            );
        }
        *budget -= bytes.len() as u64;
        let fingerprint = Embedded {
            depth: depth + 1,
            sha256: Sha256::digest(&bytes).into(),
        };
        let child = ZipArchive::new(Cursor::new(bytes))
            .map_err(|error| format!("{PROFILE}: {nested_source}: {error}"))?;
        collect(child, nested_source, mods, budget, Some(fingerprint))?;
    }
    module.source = source;
    module.embedded = embedded;
    mods.push(module);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn jar(metadata: &str, nested: &[(&str, &[u8])]) -> Vec<u8> {
        let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
        archive
            .start_file("fabric.mod.json", SimpleFileOptions::default())
            .unwrap();
        archive.write_all(metadata.as_bytes()).unwrap();
        for (name, bytes) in nested {
            archive
                .start_file(*name, SimpleFileOptions::default())
                .unwrap();
            archive.write_all(bytes).unwrap();
        }
        archive.finish().unwrap().into_inner()
    }

    #[test]
    fn resolves_server_dependencies_from_original_descriptors() {
        let root = tempfile::tempdir().unwrap();
        let nested = jar(
            r#"{"schemaVersion":1,"id":"nested","version":"2.3.4+release","provides":["alias"],
                "depends":{"fabric-transfer-api-v1":">=5.1.0"}}"#,
            &[],
        );
        let client = jar(
            r#"{"schemaVersion":1,"id":"client","version":"1","environment":"client",
                "depends":{"missing":"*"}}"#,
            &[],
        );
        let top = jar(
            r#"{"schemaVersion":1,"id":"root_mod","version":"1","depends":{
                "alias":["~1.0","~2.3 >=2.3.4"],"minecraft":">=26.3- <26.4",
                "fabricloader":"0.20.x","java":">=25"},
                "breaks":{"nested":"<2.3"},
                "jars":[{"file":"META-INF/jars/renamed.jar"},{"file":"client.jar"}]}"#,
            &[
                ("META-INF/jars/renamed.jar", &nested),
                ("client.jar", &client),
            ],
        );
        let path = Path::new("extension.jar");
        std::fs::write(root.path().join(path), top).unwrap();
        let mods = resolve(root.path(), [path]).unwrap();
        let summary = mods
            .iter()
            .map(|module| {
                (
                    module.id.as_str(),
                    module.version.as_str(),
                    module.source.as_str(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            summary,
            [
                (
                    "nested",
                    "2.3.4+release",
                    "extension.jar!/META-INF/jars/renamed.jar"
                ),
                ("root_mod", "1", "extension.jar"),
            ]
        );
    }

    #[test]
    fn rejects_unavailable_incompatible_or_conflicting_dependencies() {
        let root = tempfile::tempdir().unwrap();
        let path = Path::new("extension.jar");
        for (requirements, expected) in [
            (r#""depends":{"missing":"*"}"#, "falta missing"),
            (r#""environment":"client""#, "mod solo para cliente"),
            (r#""depends":{"minecraft":"~26.4"}"#, "minecraft ~26.4"),
            (r#""depends":{"java":"<25"}"#, "disponible 25"),
            (
                r#""breaks":{"fabricloader":"*"}"#,
                "conflicto con fabricloader",
            ),
            (
                r#""breaks":{"missing":">"}"#,
                "rango Fabric de missing fuera del perfil",
            ),
            (
                r#""jars":[{"file":"missing.jar"}]"#,
                "extension.jar!/missing.jar",
            ),
        ] {
            let metadata =
                format!(r#"{{"schemaVersion":1,"id":"root_mod","version":"1",{requirements}}}"#);
            std::fs::write(root.path().join(path), jar(&metadata, &[])).unwrap();
            let error = resolve(root.path(), [path]).unwrap_err().to_string();
            assert!(error.contains(expected), "{error}");
            assert!(error.contains("extension.jar"), "{error}");
        }
    }

    #[test]
    fn rejects_distinct_nested_jars_with_the_same_identity() {
        let root = tempfile::tempdir().unwrap();
        let path = Path::new("extension.jar");
        let first = jar(r#"{"schemaVersion":1,"id":"library","version":"1"}"#, &[]);
        for metadata in [
            r#"{"schemaVersion":1,"id":"library","version":"1","name":"Other archive"}"#,
            r#"{"schemaVersion":1,"id":"other","version":"1","provides":["library"]}"#,
        ] {
            let second = jar(metadata, &[]);
            let top = jar(
                r#"{"schemaVersion":1,"id":"root_mod","version":"1",
                    "jars":[{"file":"first.jar"},{"file":"second.jar"}]}"#,
                &[("first.jar", &first), ("second.jar", &second)],
            );
            std::fs::write(root.path().join(path), top).unwrap();
            let error = resolve(root.path(), [path]).unwrap_err().to_string();
            assert!(
                error.contains("proveedor Fabric duplicado para library"),
                "{error}"
            );
            assert!(error.contains("extension.jar!/first.jar"), "{error}");
            assert!(error.contains("extension.jar!/second.jar"), "{error}");
        }
    }
}

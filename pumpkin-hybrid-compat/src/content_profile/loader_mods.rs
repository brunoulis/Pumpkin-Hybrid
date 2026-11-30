//! Forge's `META-INF/mods.toml` and NeoForge's `META-INF/neoforge.mods.toml`: the mods each JAR
//! declares, the dependencies between them and with the platform, their version ranges (Maven's,
//! as FML reads them) and the load order their `BEFORE`/`AFTER` orderings give.

use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    path::Path,
};

use pumpkin_hybrid_compat::{Result, jar_reader::JarReader};
use serde::Deserialize;
use zip::ZipArchive;

use super::Loader;

/// What the platform provides, as a mod list sees it: Minecraft, the loader and its language
/// providers (`javafml` and `lowcodefml` share FML's version).
fn built_ins(loader: Loader) -> &'static [(&'static str, &'static str)] {
    match loader {
        // NeoForge 26.3.0.113 runs FancyModLoader 12.0.12.
        Loader::NeoForge => &[
            ("minecraft", "26.3"),
            ("neoforge", "26.3.0.113"),
            ("javafml", "12.0.12"),
            ("lowcodefml", "12.0.12"),
        ],
        // Forge 26.3-66.1.9's language providers carry its version.
        Loader::Forge => &[
            ("minecraft", "26.3"),
            ("forge", "66.1.9"),
            ("javafml", "66.1.9"),
            ("lowcodefml", "66.1.9"),
        ],
        Loader::Fabric => &[],
    }
}

fn metadata_path(loader: Loader) -> &'static str {
    match loader {
        Loader::NeoForge => "META-INF/neoforge.mods.toml",
        _ => "META-INF/mods.toml",
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    /// Optional in NeoForge's (FallingTree leaves both out): `javafml`, any version.
    #[serde(default = "javafml")]
    mod_loader: String,
    #[serde(default)]
    loader_version: String,
    #[serde(default)]
    mods: Vec<ModEntry>,
    #[serde(default)]
    dependencies: BTreeMap<String, Vec<DependencyEntry>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModEntry {
    mod_id: String,
    #[serde(default = "default_version")]
    version: String,
}

fn javafml() -> String {
    "javafml".into()
}

fn default_version() -> String {
    "1".into()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DependencyEntry {
    mod_id: String,
    /// NeoForge's: `required`, `optional`, `incompatible` or `discouraged`.
    #[serde(rename = "type")]
    kind: Option<String>,
    /// Forge's: required or optional.
    mandatory: Option<bool>,
    #[serde(default)]
    version_range: String,
    #[serde(default)]
    ordering: String,
    #[serde(default)]
    side: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Required,
    Optional,
    Incompatible,
    Discouraged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ordering {
    None,
    Before,
    After,
}

#[derive(Debug)]
struct Dependency {
    id: String,
    kind: Kind,
    range: String,
    ordering: Ordering,
}

/// A mod a Forge or NeoForge JAR declares.
#[derive(Debug)]
pub(crate) struct LoaderMod {
    pub id: String,
    pub version: String,
    /// The JAR, relative to the instance.
    pub source: String,
    dependencies: Vec<Dependency>,
}

/// The mods `path` declares for `loader`, none when it has no metadata for it.
fn read(path: &Path, source: &str, loader: Loader) -> Result<Vec<LoaderMod>> {
    let mut archive = ZipArchive::new(JarReader::open(path)?)?;
    let name = metadata_path(loader);
    let Ok(mut entry) = archive.by_name(name) else {
        return Ok(Vec::new());
    };
    let mut text = String::new();
    entry
        .by_ref()
        .take(1 << 20)
        .read_to_string(&mut text)
        .map_err(|error| format!("{source}: {name}: {error}"))?;
    drop(entry);
    let metadata: Metadata =
        toml::from_str(&text).map_err(|error| format!("{source}: {name}: {error}"))?;
    let language = built_ins(loader)
        .iter()
        .find(|(id, _)| *id == metadata.mod_loader)
        .filter(|(id, _)| matches!(*id, "javafml" | "lowcodefml"))
        .ok_or_else(|| {
            format!(
                "{source}: {name}: lenguaje {:?} fuera del perfil (javafml o lowcodefml)",
                metadata.mod_loader
            )
        })?;
    if !in_range(language.1, &metadata.loader_version) {
        return Err(format!(
            "{source}: {name}: requiere {} {}; disponible {}",
            language.0, metadata.loader_version, language.1
        )
        .into());
    }
    let mut jar_version = || -> Result<String> {
        let mut manifest = String::new();
        archive
            .by_name("META-INF/MANIFEST.MF")
            .map_err(|_| format!("{source}: version = \"${{file.jarVersion}}\" sin META-INF/MANIFEST.MF"))?
            .take(1 << 16)
            .read_to_string(&mut manifest)?;
        manifest
            .lines()
            .find_map(|line| line.strip_prefix("Implementation-Version:"))
            .map(|version| version.trim().to_owned())
            .ok_or_else(|| format!("{source}: version = \"${{file.jarVersion}}\" sin Implementation-Version").into())
    };
    let mut mods = Vec::new();
    for entry in metadata.mods {
        let version = if entry.version == "${file.jarVersion}" {
            jar_version()?
        } else {
            entry.version
        };
        let mut dependencies = Vec::new();
        for dependency in metadata.dependencies.get(&entry.mod_id).into_iter().flatten() {
            // A client-side dependency does not bind a server.
            if dependency.side.eq_ignore_ascii_case("CLIENT") {
                continue;
            }
            let kind = match (dependency.kind.as_deref(), dependency.mandatory) {
                (Some(kind), _) => match kind.to_ascii_lowercase().as_str() {
                    "required" => Kind::Required,
                    "optional" => Kind::Optional,
                    "incompatible" => Kind::Incompatible,
                    "discouraged" => Kind::Discouraged,
                    other => {
                        return Err(format!(
                            "{source}: {}: tipo de dependencia {other:?} desconocido",
                            entry.mod_id
                        )
                        .into());
                    }
                },
                (None, Some(false)) => Kind::Optional,
                (None, _) => Kind::Required,
            };
            let ordering = match dependency.ordering.to_ascii_uppercase().as_str() {
                "" | "NONE" => Ordering::None,
                "BEFORE" => Ordering::Before,
                "AFTER" => Ordering::After,
                other => {
                    return Err(format!(
                        "{source}: {}: orden {other:?} desconocido",
                        entry.mod_id
                    )
                    .into());
                }
            };
            if parse_range(&dependency.version_range).is_none() {
                return Err(format!(
                    "{source}: {}: rango de {} inválido: {:?}",
                    entry.mod_id, dependency.mod_id, dependency.version_range
                )
                .into());
            }
            dependencies.push(Dependency {
                id: dependency.mod_id.clone(),
                kind,
                range: dependency.version_range.clone(),
                ordering,
            });
        }
        mods.push(LoaderMod {
            id: entry.mod_id,
            version,
            source: source.to_owned(),
            dependencies,
        });
    }
    Ok(mods)
}

/// The mods of `paths` (relative to `instance`) checked against each other and the platform,
/// in load order: each after what it orders itself after, then by id.
pub(super) fn resolve<'a>(
    instance: &Path,
    loader: Loader,
    paths: impl IntoIterator<Item = &'a Path>,
) -> Result<Vec<LoaderMod>> {
    let profile = loader.profile();
    let mut mods = Vec::new();
    for path in paths {
        let source = path.display().to_string();
        mods.extend(
            read(&instance.join(path), &source, loader)
                .map_err(|error| format!("{profile}: {error}"))?,
        );
    }
    let mut providers: BTreeMap<&str, (&str, &str)> = built_ins(loader)
        .iter()
        .map(|&(id, version)| (id, (version, "la plataforma")))
        .collect();
    for module in &mods {
        if let Some((_, other)) =
            providers.insert(&module.id, (&module.version, &module.source))
        {
            return Err(format!(
                "{profile}: {}: el mod {} ya lo declara {other}",
                module.source, module.id
            )
            .into());
        }
    }
    for module in &mods {
        for dependency in &module.dependencies {
            let present = providers.get(dependency.id.as_str());
            let matching = present.is_some_and(|(version, _)| in_range(version, &dependency.range));
            let range = if dependency.range.is_empty() { "*" } else { &dependency.range };
            match (dependency.kind, present) {
                (Kind::Required, None) => {
                    return Err(format!(
                        "{profile}: {} ({}): falta {} {range}",
                        module.source, module.id, dependency.id
                    )
                    .into());
                }
                (Kind::Required | Kind::Optional, Some((version, source))) if !matching => {
                    return Err(format!(
                        "{profile}: {} ({}) requiere {} {range}; disponible {version} ({source})",
                        module.source, module.id, dependency.id
                    )
                    .into());
                }
                (Kind::Incompatible, Some((version, source))) if matching => {
                    return Err(format!(
                        "{profile}: {} ({}) es incompatible con {} {version} ({source})",
                        module.source, module.id, dependency.id
                    )
                    .into());
                }
                (Kind::Discouraged, Some((version, source))) if matching => {
                    eprintln!(
                        "{profile}: {} ({}) desaconseja {} {version} ({source})",
                        module.source, module.id, dependency.id
                    );
                }
                _ => {}
            }
        }
    }
    order(mods, profile)
}

/// FML's load order: `AFTER` puts a mod after its dependency and `BEFORE` before it, among the
/// mods present; ties go by id.
fn order(mods: Vec<LoaderMod>, profile: &str) -> Result<Vec<LoaderMod>> {
    let index: BTreeMap<&str, usize> = mods
        .iter()
        .enumerate()
        .map(|(at, module)| (module.id.as_str(), at))
        .collect();
    let mut after: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); mods.len()];
    for (at, module) in mods.iter().enumerate() {
        for dependency in &module.dependencies {
            let Some(&other) = index.get(dependency.id.as_str()) else {
                continue;
            };
            match dependency.ordering {
                Ordering::After => {
                    after[at].insert(other);
                }
                Ordering::Before => {
                    after[other].insert(at);
                }
                Ordering::None => {}
            }
        }
    }
    let mut ready: BTreeSet<(&str, usize)> = mods
        .iter()
        .enumerate()
        .filter(|(at, _)| after[*at].is_empty())
        .map(|(at, module)| (module.id.as_str(), at))
        .collect();
    let mut sorted = Vec::with_capacity(mods.len());
    while let Some(next) = ready.pop_first() {
        sorted.push(next.1);
        for (at, module) in mods.iter().enumerate() {
            if after[at].remove(&next.1) && after[at].is_empty() {
                ready.insert((module.id.as_str(), at));
            }
        }
    }
    if sorted.len() < mods.len() {
        let cycle = mods
            .iter()
            .enumerate()
            .filter(|(at, _)| !after[*at].is_empty())
            .map(|(_, module)| module.id.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(format!("{profile}: orden de carga circular entre {cycle}").into());
    }
    let mut slots: Vec<Option<LoaderMod>> = mods.into_iter().map(Some).collect();
    Ok(sorted
        .into_iter()
        .filter_map(|at| slots[at].take())
        .collect())
}

/// A bound of a range and whether it is inclusive.
type Bound<'a> = Option<(&'a str, bool)>;

/// A Maven version range as FML reads it: `[a,b)`, `(,b]`, `[a]`, unions of them, or a bare
/// version or `*` or nothing, which any version satisfies.
fn parse_range(spec: &str) -> Option<Vec<(Bound<'_>, Bound<'_>)>> {
    let spec = spec.trim();
    if spec.is_empty() || spec == "*" || !spec.starts_with(['[', '(']) {
        return Some(vec![(None, None)]);
    }
    let mut restrictions = Vec::new();
    let mut rest = spec;
    while !rest.is_empty() {
        let close = rest.find([']', ')'])?;
        let (body, tail) = rest.split_at(close + 1);
        let lower_inclusive = body.starts_with('[');
        let upper_inclusive = body.ends_with(']');
        let inner = &body[1..body.len() - 1];
        let restriction = match inner.split_once(',') {
            None => {
                let version = inner.trim();
                if version.is_empty() || !lower_inclusive || !upper_inclusive {
                    return None;
                }
                (Some((version, true)), Some((version, true)))
            }
            Some((low, high)) => {
                let (low, high) = (low.trim(), high.trim());
                (
                    (!low.is_empty()).then_some((low, lower_inclusive)),
                    (!high.is_empty()).then_some((high, upper_inclusive)),
                )
            }
        };
        restrictions.push(restriction);
        rest = tail.trim_start().strip_prefix(',').unwrap_or(tail).trim_start();
    }
    Some(restrictions)
}

/// Whether `version` is in `spec`; an unreadable range is never matched.
fn in_range(version: &str, spec: &str) -> bool {
    parse_range(spec).is_some_and(|restrictions| {
        restrictions.iter().any(|(low, high)| {
            low.is_none_or(|(bound, inclusive)| {
                let order = compare(version, bound);
                order.is_gt() || (inclusive && order.is_eq())
            }) && high.is_none_or(|(bound, inclusive)| {
                let order = compare(version, bound);
                order.is_lt() || (inclusive && order.is_eq())
            })
        })
    })
}

#[derive(Debug, PartialEq, Eq)]
enum Item {
    Number(String),
    Qualifier(String),
}

/// Maven's `ComparableVersion` items: numbers and qualifiers, split at `.`, `-` and where digits
/// meet letters.
// shortcut: Maven nests the items after a `-` in a sublist, which orders `1-1` against `1.1`
// differently; no mod range in the corpus depends on it. Model the sublists if one does.
fn items(version: &str) -> Vec<Item> {
    let mut items = Vec::new();
    let mut current = String::new();
    let mut digits = false;
    let flush = |current: &mut String, digits: bool, items: &mut Vec<Item>| {
        if !current.is_empty() {
            let text = std::mem::take(current);
            items.push(if digits {
                Item::Number(text.trim_start_matches('0').to_owned())
            } else {
                Item::Qualifier(text)
            });
        }
    };
    for c in version.to_ascii_lowercase().chars() {
        if c == '.' || c == '-' || c == '_' || c == '+' {
            flush(&mut current, digits, &mut items);
            continue;
        }
        let is_digit = c.is_ascii_digit();
        if !current.is_empty() && is_digit != digits {
            flush(&mut current, digits, &mut items);
        }
        digits = is_digit;
        current.push(c);
    }
    flush(&mut current, digits, &mut items);
    items
}

/// A qualifier's rank: alpha < beta < milestone < rc < snapshot < release < sp < any other.
fn rank(qualifier: &str) -> (u8, &str) {
    match qualifier {
        "alpha" | "a" => (0, ""),
        "beta" | "b" => (1, ""),
        "milestone" | "m" => (2, ""),
        "rc" | "cr" => (3, ""),
        "snapshot" => (4, ""),
        "" | "ga" | "final" | "release" => (5, ""),
        "sp" => (6, ""),
        other => (7, other),
    }
}

fn compare(left: &str, right: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering::{Equal, Greater, Less};
    let (left, right) = (items(left), items(right));
    let number = |text: &str, other: &str| text.len().cmp(&other.len()).then_with(|| text.cmp(other));
    for at in 0..left.len().max(right.len()) {
        let order = match (left.get(at), right.get(at)) {
            (Some(Item::Number(a)), Some(Item::Number(b))) => number(a, b),
            (Some(Item::Number(a)), None) => number(a, ""),
            (None, Some(Item::Number(b))) => number("", b),
            (Some(Item::Number(_)), Some(Item::Qualifier(_))) => Greater,
            (Some(Item::Qualifier(_)), Some(Item::Number(_))) => Less,
            (Some(Item::Qualifier(a)), Some(Item::Qualifier(b))) => rank(a).cmp(&rank(b)),
            (Some(Item::Qualifier(a)), None) => rank(a).cmp(&rank("")),
            (None, Some(Item::Qualifier(b))) => rank("").cmp(&rank(b)),
            (None, None) => Equal,
        };
        if order != Equal {
            return order;
        }
    }
    Equal
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn maven_ranges_and_versions_as_fml_reads_them() {
        for (version, spec, expected) in [
            ("26.3", "[26.3]", true),
            ("26.3.0", "[26.3]", true),
            ("26.3.1", "[26.3]", false),
            ("66.1.9", "[66.0.9,)", true),
            ("66.0.8", "[66.0.9,)", false),
            ("26.3.0.113", "[4,)", true),
            ("12.0.12", "[4,)", true),
            ("8.87", "[8.40,)", true),
            // Numbers compare as integers: 8.4 is before 8.40.
            ("8.4", "[8.40,)", false),
            ("8.39", "[8.40,)", false),
            ("2.0", "[1.0,2.0)", false),
            ("1.9.9", "[1.0,2.0)", true),
            ("1.0", "(1.0,2.0)", false),
            ("0.5", "(,1.0],[1.2,)", true),
            ("1.1", "(,1.0],[1.2,)", false),
            ("1.3", "(,1.0],[1.2,)", true),
            ("5", "*", true),
            ("5", "", true),
            ("5", "1.0", true),
            ("1.0-beta", "[1.0,)", false),
            ("1.0-rc1", "[1.0-beta,1.0)", true),
        ] {
            assert_eq!(in_range(version, spec), expected, "{version} in {spec}");
        }
        assert!(parse_range("[1.0").is_none() && parse_range("(1.0)").is_none());
    }

    fn jar(path: &Path, entries: &[(&str, &str)]) {
        let mut jar = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (name, text) in entries {
            jar.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            jar.write_all(text.as_bytes()).unwrap();
        }
        jar.finish().unwrap();
    }

    fn neoforge_mod(id: &str, version: &str, dependencies: &str) -> String {
        format!(
            "modLoader=\"javafml\"\nloaderVersion=\"[4,)\"\nlicense=\"MIT\"\n[[mods]]\nmodId=\"{id}\"\nversion=\"{version}\"\n{dependencies}"
        )
    }

    #[test]
    fn dependencies_versions_and_load_order() {
        let scratch = tempfile::tempdir().unwrap();
        let instance = scratch.path();
        std::fs::create_dir(instance.join("mods")).unwrap();
        let meta = "META-INF/neoforge.mods.toml";
        jar(
            &instance.join("mods/library.jar"),
            &[(meta, &neoforge_mod("library", "${file.jarVersion}", "")), ("META-INF/MANIFEST.MF", "Manifest-Version: 1.0\nImplementation-Version: 2.5\n")],
        );
        jar(
            &instance.join("mods/addon.jar"),
            &[(meta, &neoforge_mod("addon", "1.0", "[[dependencies.addon]]\nmodId=\"library\"\ntype=\"required\"\nversionRange=\"[2.0,)\"\nordering=\"AFTER\"\nside=\"BOTH\"\n[[dependencies.addon]]\nmodId=\"minecraft\"\ntype=\"required\"\nversionRange=\"[26.3]\"\n[[dependencies.addon]]\nmodId=\"jei\"\ntype=\"optional\"\nversionRange=\"[1,)\"\n[[dependencies.addon]]\nmodId=\"viewer\"\nversionRange=\"[1,)\"\nside=\"CLIENT\"\n"))],
        );
        // `aaa` sorts first by id but asks to load after `addon`.
        jar(
            &instance.join("mods/aaa.jar"),
            &[(meta, &neoforge_mod("aaa", "1", "[[dependencies.aaa]]\nmodId=\"addon\"\ntype=\"optional\"\nordering=\"AFTER\"\n"))],
        );
        let paths = ["mods/aaa.jar", "mods/addon.jar", "mods/library.jar"].map(Path::new);
        let mods = resolve(instance, Loader::NeoForge, paths).unwrap();
        let order: Vec<_> = mods.iter().map(|module| (module.id.as_str(), module.version.as_str())).collect();
        assert_eq!(order, [("library", "2.5"), ("addon", "1.0"), ("aaa", "1")]);
        // NeoForge's metadata may leave out the language and its version, as FallingTree's does.
        jar(&instance.join("mods/bare.jar"), &[(meta, "license=\"LGPL-3.0\"\n[[mods]]\nmodId=\"bare\"\nversion=\"25\"\n")]);
        let bare = resolve(instance, Loader::NeoForge, [Path::new("mods/bare.jar")]).unwrap();
        assert_eq!((bare[0].id.as_str(), bare[0].version.as_str()), ("bare", "25"));
        // The same JARs declare nothing for Forge.
        assert!(resolve(instance, Loader::Forge, paths).unwrap().is_empty());

        // Too old a library.
        jar(&instance.join("mods/library.jar"), &[(meta, &neoforge_mod("library", "1.9", ""))]);
        let error = resolve(instance, Loader::NeoForge, paths).unwrap_err().to_string();
        assert!(error.contains("mods/addon.jar (addon) requiere library [2.0,); disponible 1.9 (mods/library.jar)"), "{error}");
        // A missing required one, an incompatible one and a cycle.
        let error = resolve(instance, Loader::NeoForge, [Path::new("mods/addon.jar")]).unwrap_err().to_string();
        assert!(error.contains("falta library [2.0,)"), "{error}");
        jar(&instance.join("mods/rival.jar"), &[(meta, &neoforge_mod("rival", "1", "[[dependencies.rival]]\nmodId=\"aaa\"\ntype=\"incompatible\"\n"))]);
        let error = resolve(instance, Loader::NeoForge, ["mods/aaa.jar", "mods/rival.jar"].map(Path::new)).unwrap_err().to_string();
        assert!(error.contains("(rival) es incompatible con aaa 1 (mods/aaa.jar)"), "{error}");
        // aaa after addon, addon after loop, loop after aaa.
        jar(&instance.join("mods/loop.jar"), &[(meta, &neoforge_mod("loop", "1", "[[dependencies.loop]]\nmodId=\"addon\"\ntype=\"optional\"\nordering=\"BEFORE\"\n[[dependencies.loop]]\nmodId=\"aaa\"\ntype=\"optional\"\nordering=\"AFTER\"\n"))]);
        jar(&instance.join("mods/library.jar"), &[(meta, &neoforge_mod("library", "3", ""))]);
        let error = resolve(instance, Loader::NeoForge, ["mods/aaa.jar", "mods/addon.jar", "mods/library.jar", "mods/loop.jar"].map(Path::new)).unwrap_err().to_string();
        assert!(error.contains("orden de carga circular entre aaa, addon, loop"), "{error}");
        // A language the platform does not have, and a duplicated mod id.
        jar(&instance.join("mods/kotlin.jar"), &[(meta, "modLoader=\"kotlinforforge\"\nloaderVersion=\"[5,)\"\n[[mods]]\nmodId=\"k\"\n")]);
        let error = resolve(instance, Loader::NeoForge, [Path::new("mods/kotlin.jar")]).unwrap_err().to_string();
        assert!(error.contains("lenguaje \"kotlinforforge\" fuera del perfil"), "{error}");
        let error = resolve(instance, Loader::NeoForge, ["mods/library.jar", "mods/library.jar"].map(Path::new)).unwrap_err().to_string();
        assert!(error.contains("el mod library ya lo declara mods/library.jar"), "{error}");
    }

    #[test]
    fn forge_reads_mandatory_and_its_own_platform() {
        let scratch = tempfile::tempdir().unwrap();
        let instance = scratch.path();
        std::fs::create_dir(instance.join("mods")).unwrap();
        // Random Items Command 1.1's own metadata.
        jar(
            &instance.join("mods/randomitem.jar"),
            &[("META-INF/mods.toml", "modLoader=\"javafml\"\nloaderVersion=\"[66,)\"\nlicense=\"All Rights Reserved\"\n[[mods]]\nmodId=\"randomitem\"\nversion=\"1.1\"\n[[dependencies.randomitem]]\nmodId=\"forge\"\nmandatory=true\nversionRange=\"[66.0.9,)\"\nordering=\"NONE\"\nside=\"BOTH\"\n[[dependencies.randomitem]]\nmodId=\"minecraft\"\nmandatory=true\nversionRange=\"[26.3]\"\nordering=\"NONE\"\nside=\"BOTH\"\n")],
        );
        let mods = resolve(instance, Loader::Forge, [Path::new("mods/randomitem.jar")]).unwrap();
        assert_eq!(mods.len(), 1);
        assert_eq!(mods[0].dependencies.iter().filter(|d| d.kind == Kind::Required).count(), 2);
        // NeoForge has no `forge` mod, and its FML is too old for Forge's language range.
        jar(&instance.join("mods/randomitem.jar"), &[("META-INF/neoforge.mods.toml", "modLoader=\"javafml\"\nloaderVersion=\"[66,)\"\n[[mods]]\nmodId=\"randomitem\"\n")]);
        let error = resolve(instance, Loader::NeoForge, [Path::new("mods/randomitem.jar")]).unwrap_err().to_string();
        assert!(error.contains("requiere javafml [66,); disponible 12.0.12"), "{error}");
    }

    #[test]
    #[ignore = "set PUMPKIN_SERILUM_MODS to a folder with collective-26.3.0-8.87.jar and firstjoinmessage-26.3.0-3.9.jar"]
    fn serilums_multi_loader_jars_resolve_for_both_forges() {
        let folder = std::path::PathBuf::from(std::env::var_os("PUMPKIN_SERILUM_MODS").unwrap());
        let paths = ["firstjoinmessage-26.3.0-3.9.jar", "collective-26.3.0-8.87.jar"].map(Path::new);
        for loader in [Loader::NeoForge, Loader::Forge] {
            let mods = resolve(&folder, loader, paths).unwrap();
            let ids: Vec<_> = mods.iter().map(|module| module.id.as_str()).collect();
            assert_eq!(ids, ["collective", "firstjoinmessage"], "{loader:?}");
        }
    }
}

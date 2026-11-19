//! Inventory for the pinned Minecraft 26.3 Fabric content profile.
mod dependencies;

use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Seek},
    path::{Path, PathBuf},
};

use pumpkin_hybrid_compat::Result;
use serde::Deserialize;
use zip::ZipArchive;

use super::{Artifact, aot_profile, checksum, write_default};

const PROFILE: &str = "Fabric 26.3 AOT";
const BLOCKER_CONFIG: &str = "plugins/CommandBlocker/config.yml";

pub(super) struct ContentProfile {
    required: [Artifact<'static>; 3],
    fabric_api: Artifact<'static>,
    teleport: Artifact<'static>,
    announcements: [Artifact<'static>; 2],
    blocker: Artifact<'static>,
}

pub(super) struct ContentPlan {
    pub pot: PathBuf,
    pub tech_reborn: PathBuf,
    pub clumps: PathBuf,
    pub plugin: PathBuf,
    pub fabric_api: Option<PathBuf>,
    pub teleport: Option<PathBuf>,
    pub command_blocker: Option<PathBuf>,
    pub fabric_mods: Vec<dependencies::Mod>,
}

impl ContentProfile {
    pub fn load() -> Result<Self> {
        let entries = include_str!("../content-artifacts.lock")
            .lines()
            .map(Artifact::parse)
            .collect::<Result<Vec<_>>>()?;
        let [pot, tech_reborn, fabric_api, announcements] = entries
            .try_into()
            .map_err(|_| "Se esperaban cuatro JAR en content-artifacts.lock")?;
        if [
            pot.role,
            tech_reborn.role,
            fabric_api.role,
            announcements.role,
        ] != [
            "farmers-delight",
            "tech-reborn",
            "fabric-api",
            "announcements",
        ] {
            return Err("Roles incorrectos en content-artifacts.lock".into());
        }
        let [mut teleport, plugin, blocker, clumps] = aot_profile()?;
        teleport.role = "teleport-commands";
        Ok(Self {
            required: [pot, tech_reborn, clumps],
            fabric_api,
            teleport,
            announcements: [plugin, announcements],
            blocker,
        })
    }

    pub fn install(&self, instance: &Path, command_blocker: bool, teleport: bool) -> Result<()> {
        let found = self.installed_mods(instance)?;
        let (announcements, blocker) = self.resolve_plugins(instance, None)?;
        for artifact in &self.required {
            if !found.contains_key(artifact.role) {
                artifact.install(instance)?;
            }
        }
        if teleport && !found.contains_key(self.teleport.role) {
            self.teleport.install(instance)?;
        }
        if announcements.is_none() {
            self.announcements[0].install(instance)?;
        }
        if command_blocker || blocker.is_some() {
            if blocker.is_none() {
                self.blocker.install(instance)?;
            }
            let config = instance.join(BLOCKER_CONFIG);
            fs::create_dir_all(
                config
                    .parent()
                    .ok_or("Ruta de configuración de CommandBlocker inválida")?,
            )?;
            write_default(
                &config,
                "Mode: BLACKLIST\nCommands:\n  - /msg\n  - /tell\n  - /w\nMessage: \"CommandBlocker blocked that command.\"\n",
            )?;
        }
        Ok(())
    }

    pub fn install_client(&self, directory: &Path) -> Result<()> {
        let found = self.installed_mods(directory)?;
        for artifact in self.required.iter().chain([&self.fabric_api]) {
            if !found.contains_key(artifact.role) {
                artifact.install(directory)?;
            }
        }
        Ok(())
    }

    pub fn resolve(&self, instance: &Path, custom_plugin: Option<&str>) -> Result<ContentPlan> {
        let mut found = self.installed_mods(instance)?;
        let mut take = |role| {
            found
                .remove(role)
                .ok_or_else(|| format!("{PROFILE}: falta {role} en mods/"))
        };
        let [pot, tech_reborn, clumps] = &self.required;
        let (plugin, command_blocker) = self.resolve_plugins(instance, custom_plugin)?;
        let plugin = plugin
            .ok_or_else(|| format!("{PROFILE}: falta un JAR Bukkit de anuncios en plugins/"))?;
        if command_blocker.is_some() && !instance.join(BLOCKER_CONFIG).is_file() {
            return Err(format!("{PROFILE}: falta {BLOCKER_CONFIG}. Ejecuta prepare-content-aot --command-blocker para prepararlo").into());
        }
        let pot = take(pot.role)?;
        let tech_reborn = take(tech_reborn.role)?;
        let clumps = take(clumps.role)?;
        let teleport = found.remove(self.teleport.role);
        let fabric_mods = dependencies::resolve(
            instance,
            [pot.as_path(), tech_reborn.as_path(), clumps.as_path()]
                .into_iter()
                .chain(teleport.as_deref()),
        )?;
        Ok(ContentPlan {
            pot,
            tech_reborn,
            clumps,
            plugin,
            command_blocker,
            fabric_api: found.remove(self.fabric_api.role),
            teleport,
            fabric_mods,
        })
    }

    fn installed_mods(&self, instance: &Path) -> Result<BTreeMap<&'static str, PathBuf>> {
        let mut found = BTreeMap::new();
        for path in jars(instance, "mods")? {
            let hash = checksum(&instance.join(&path))?;
            let artifact = self
                .required
                .iter()
                .chain([&self.fabric_api, &self.teleport])
                .find(|artifact| artifact.hash == hash);
            let Some(artifact) = artifact else {
                let actual =
                    describe_mod(&instance.join(&path)).unwrap_or_else(|error| error.to_string());
                return Err(format!(
                    "{PROFILE}: {}: {actual}. SHA-256 fuera del perfil",
                    path.display()
                )
                .into());
            };
            if let Some(previous) = found.insert(artifact.role, path.clone()) {
                return Err(format!(
                    "{PROFILE}: {} duplicado en {} y {}",
                    artifact.role,
                    previous.display(),
                    path.display()
                )
                .into());
            }
        }
        Ok(found)
    }

    fn resolve_plugins(
        &self,
        instance: &Path,
        explicit: Option<&str>,
    ) -> Result<(Option<PathBuf>, Option<PathBuf>)> {
        let mut announcements = Vec::new();
        let mut blocker = None;
        for path in jars(instance, "plugins")? {
            let hash = checksum(&instance.join(&path))?;
            if hash == self.blocker.hash {
                if let Some(previous) = blocker.replace(path.clone()) {
                    return Err(format!(
                        "{PROFILE}: CommandBlocker duplicado en {} y {}",
                        Path::display(&previous),
                        path.display()
                    )
                    .into());
                }
            } else if explicit.is_none() {
                announcements.push((path, hash));
            }
        }
        let announcement = match (explicit, announcements.as_slice()) {
            (Some(path), _) => {
                let path = PathBuf::from(path);
                if !instance.join(&path).is_file() {
                    return Err(format!(
                        "{PROFILE}: {} debe ser un archivo JAR de plugin",
                        path.display()
                    )
                    .into());
                }
                Some(path)
            }
            (None, []) => None,
            (None, [(path, hash)]) => {
                if !self
                    .announcements
                    .iter()
                    .any(|artifact| artifact.hash == *hash)
                {
                    return Err(format!("{PROFILE}: {} no coincide con un plugin fijado. Usa --bukkit para seleccionar un JAR propio", path.display()).into());
                }
                Some(path.clone())
            }
            (None, multiple) => {
                let paths = multiple
                    .iter()
                    .map(|(path, _)| path.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(format!("{PROFILE}: varios JAR de anuncios en plugins/ ({paths}). Selecciona uno con --bukkit").into());
            }
        };
        Ok((announcement, blocker))
    }
}

fn jars(instance: &Path, folder: &str) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    let directory = instance.join(folder);
    let entries = match fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(paths),
        Err(error) => return Err(format!("{}: {error}", directory.display()).into()),
    };
    for entry in entries {
        let entry = entry?;
        let path = Path::new(folder).join(entry.file_name());
        if !path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("jar"))
            || entry.file_type()?.is_dir()
        {
            continue;
        }
        if !entry.path().is_file() {
            return Err(format!("{} debe ser un archivo JAR", path.display()).into());
        }
        paths.push(path);
    }
    paths.sort();
    Ok(paths)
}

#[derive(Deserialize)]
struct FabricIdentity {
    id: String,
    version: String,
}

fn describe_mod(path: &Path) -> Result<String> {
    let mut archive = ZipArchive::new(File::open(path)?)?;
    if archive
        .file_names()
        .any(|name| name == "META-INF/neoforge.mods.toml")
    {
        return Ok("JAR de NeoForge".into());
    }
    if archive
        .file_names()
        .any(|name| name == "META-INF/mods.toml")
    {
        return Ok("JAR de Forge".into());
    }
    if archive.file_names().any(|name| name == "fabric.mod.json") {
        let identity: FabricIdentity = serde_json::from_slice(&read_metadata(&mut archive)?)?;
        return Ok(format!(
            "mod Fabric {:?} (versión {:?})",
            identity.id, identity.version
        ));
    }
    Ok("JAR sin metadatos Fabric, NeoForge o Forge".into())
}

fn read_metadata(archive: &mut ZipArchive<impl Read + Seek>) -> Result<Vec<u8>> {
    let entry = archive.by_name("fabric.mod.json")?;
    const LIMIT: u64 = 128 * 1024;
    let mut bytes = Vec::new();
    entry.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err("fabric.mod.json excede 128 KiB".into());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    #[ignore = "set PUMPKIN_AOT_CONTENT_TEST_DIR to an instance prepared with prepare-content-aot --command-blocker --teleport-commands"]
    fn resolves_original_jars_after_rename_and_rejects_conflicts() {
        let source = PathBuf::from(std::env::var_os("PUMPKIN_AOT_CONTENT_TEST_DIR").unwrap());
        let scratch = tempfile::tempdir().unwrap();
        let world = scratch.path();
        let profile = ContentProfile::load().unwrap();
        fs::create_dir(world.join("mods")).unwrap();
        fs::create_dir(world.join("plugins")).unwrap();
        for (artifact, local_name) in profile.required.iter().zip([
            "mods/cocina.jar",
            "mods/maquinas.jar",
            "mods/experiencia.JAR",
        ]) {
            fs::copy(source.join(artifact.path), world.join(local_name)).unwrap();
        }
        let plugin = "plugins/anuncios.jar";
        fs::copy(
            source.join(profile.announcements[0].path),
            world.join(plugin),
        )
        .unwrap();

        let plan = profile.resolve(world, None).unwrap();
        assert_eq!(plan.pot, Path::new("mods/cocina.jar"));
        assert_eq!(plan.tech_reborn, Path::new("mods/maquinas.jar"));
        assert_eq!(plan.clumps, Path::new("mods/experiencia.JAR"));
        assert_eq!(plan.plugin, Path::new(plugin));
        assert_eq!(plan.teleport, None);
        assert!(plan.fabric_mods.iter().any(|module| {
            module.id == "reborncore"
                && module.version == "6.2.1"
                && module.source == "mods/maquinas.jar!/META-INF/jars/RebornCore-6.2.1.jar"
        }));
        assert!(plan.fabric_mods.iter().any(|module| {
            module.id == "team_reborn_energy"
                && module.version == "5.0.0"
                && module.source == "mods/maquinas.jar!/META-INF/jars/energy-5.0.0.jar"
        }));
        profile.install(world, false, false).unwrap();
        assert!(!world.join(profile.required[0].path).exists());
        assert!(!world.join(profile.announcements[0].path).exists());

        let homes = "mods/hogares.jar";
        fs::copy(source.join(profile.teleport.path), world.join(homes)).unwrap();
        let plan = profile.resolve(world, None).unwrap();
        assert_eq!(plan.teleport, Some(PathBuf::from(homes)));
        profile.install(world, false, true).unwrap();
        assert!(!world.join(profile.teleport.path).exists());
        fs::copy(world.join(homes), world.join(profile.teleport.path)).unwrap();
        let error = profile.resolve(world, None).err().unwrap().to_string();
        assert!(error.contains("teleport-commands duplicado"), "{error}");
        fs::remove_file(world.join(profile.teleport.path)).unwrap();

        let duplicate = world.join("mods/copia.jar");
        fs::copy(world.join(&plan.pot), &duplicate).unwrap();
        let error = profile.resolve(world, None).err().unwrap().to_string();
        assert!(error.contains("farmers-delight duplicado"), "{error}");
        fs::remove_file(duplicate).unwrap();

        let other = world.join("mods/otro.jar");
        let mut archive = zip::ZipWriter::new(File::create(&other).unwrap());
        archive
            .start_file(
                "META-INF/neoforge.mods.toml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
        archive.write_all(b"modLoader=\"javafml\"").unwrap();
        archive.finish().unwrap();
        let error = profile.resolve(world, None).err().unwrap().to_string();
        assert!(error.contains("mods/otro.jar: JAR de NeoForge"), "{error}");
        fs::remove_file(other).unwrap();

        let blocker = "plugins/filtro.jar";
        fs::copy(source.join(profile.blocker.path), world.join(blocker)).unwrap();
        let error = profile.resolve(world, None).err().unwrap().to_string();
        assert!(error.contains(BLOCKER_CONFIG), "{error}");
        profile.install(world, true, false).unwrap();
        let config = world.join(BLOCKER_CONFIG);
        let custom = "Mode: BLACKLIST\nCommands: [/tell]\n";
        fs::write(&config, custom).unwrap();
        profile.install(world, true, false).unwrap();
        assert_eq!(fs::read_to_string(config).unwrap(), custom);
        let plan = profile.resolve(world, None).unwrap();
        assert_eq!(plan.command_blocker, Some(PathBuf::from(blocker)));
        assert_eq!(plan.plugin, Path::new(plugin));
        let duplicate = world.join("plugins/duplicado.jar");
        fs::copy(world.join(blocker), &duplicate).unwrap();
        let error = profile
            .resolve(world, Some(plugin))
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("CommandBlocker duplicado"), "{error}");
        fs::remove_file(duplicate).unwrap();

        fs::copy(world.join(plugin), world.join("plugins/segundo.jar")).unwrap();
        let error = profile.resolve(world, None).err().unwrap().to_string();
        assert!(error.contains("--bukkit"), "{error}");
        assert_eq!(
            profile.resolve(world, Some(plugin)).unwrap().plugin,
            Path::new(plugin)
        );
        fs::remove_file(world.join(plan.clumps)).unwrap();
        let error = profile
            .resolve(world, Some(plugin))
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("falta clumps"), "{error}");
        assert!(!world.join(".aot-cache").exists());
    }
}

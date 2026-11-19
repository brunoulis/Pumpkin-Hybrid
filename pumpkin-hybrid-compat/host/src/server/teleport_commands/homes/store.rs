use pumpkin_hybrid_compat::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{
    fs::{self, File},
    io::{BufReader, ErrorKind, Write},
    path::{Path, PathBuf},
    sync::{Mutex, RwLock},
};

pub struct Store {
    directory: PathBuf,
    _lock: File,
    transactions: Mutex<()>,
    data: RwLock<Storage>,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
struct Storage {
    warps: Vec<Value>,
    players: Vec<Player>,
    #[serde(flatten)]
    other: Map<String, Value>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
struct Player {
    #[serde(rename = "UUID")]
    uuid: String,
    default_home: String,
    homes: Vec<Home>,
    #[serde(flatten)]
    other: Map<String, Value>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Home {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub world: String,
    #[serde(flatten)]
    other: Map<String, Value>,
}

impl Home {
    pub fn new(name: String, [x, y, z]: [i32; 3], world: String) -> Self {
        Self {
            name,
            x,
            y,
            z,
            world,
            other: Map::new(),
        }
    }
}

pub enum Lookup {
    NoPlayer,
    NoDefault,
    NotFound,
    Found(Home),
}

impl Store {
    pub fn open(world: &Path) -> Result<Self> {
        let directory = world.join("TeleportCommands");
        fs::create_dir_all(&directory)?;
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(directory.join(".pumpkin-hybrid.lock"))?;
        lock.try_lock()
            .map_err(|error| format!("{}: {error}", directory.display()))?;
        let path = directory.join("storage.json");
        let data = match File::open(&path) {
            Ok(file) if file.metadata()?.len() == 0 => Storage::default(),
            Ok(file) => serde_json::from_reader(BufReader::new(file))
                .map_err(|error| format!("{}: {error}", path.display()))?,
            Err(error) if error.kind() == ErrorKind::NotFound => Storage::default(),
            Err(error) => return Err(error.into()),
        };
        Ok(Self {
            directory,
            _lock: lock,
            transactions: Mutex::new(()),
            data: RwLock::new(data),
        })
    }

    pub fn add(
        &self,
        uuid: &str,
        home: Home,
        becomes_default: impl FnOnce(usize) -> bool,
    ) -> Result<bool> {
        let _transaction = self
            .transactions
            .lock()
            .map_err(|_| "Almacenamiento de hogares bloqueado")?;
        let mut changed = self
            .data
            .read()
            .map_err(|_| "Almacenamiento de hogares bloqueado")?
            .clone();
        let player = if let Some(player) = changed.players.iter_mut().find(|p| p.uuid == uuid) {
            player
        } else {
            changed.players.push(Player {
                uuid: uuid.to_owned(),
                default_home: String::new(),
                homes: Vec::new(),
                other: Map::new(),
            });
            changed
                .players
                .last_mut()
                .ok_or("No se pudo crear el registro del jugador")?
        };
        if player
            .homes
            .iter()
            .any(|existing| existing.name == home.name)
        {
            return Ok(false);
        }
        if becomes_default(player.homes.len() + 1) {
            player.default_home.clone_from(&home.name);
        }
        player.homes.push(home);

        let mut temporary = tempfile::NamedTempFile::new_in(&self.directory)?;
        serde_json::to_writer(temporary.as_file_mut(), &changed)?;
        temporary.as_file_mut().flush()?;
        temporary.as_file().sync_all()?;
        temporary.persist(self.directory.join("storage.json"))?;
        let mut view = self
            .data
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *view = changed;
        Ok(true)
    }

    pub fn lookup(&self, uuid: &str, name: &str) -> Result<Lookup> {
        let data = self
            .data
            .read()
            .map_err(|_| "Almacenamiento de hogares bloqueado")?;
        let Some(player) = data.players.iter().find(|p| p.uuid == uuid) else {
            return Ok(Lookup::NoPlayer);
        };
        let name = if name.is_empty() {
            if player.default_home.is_empty() {
                return Ok(Lookup::NoDefault);
            }
            &player.default_home
        } else {
            name
        };
        Ok(player
            .homes
            .iter()
            .find(|home| home.name == name)
            .cloned()
            .map_or(Lookup::NotFound, Lookup::Found))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loading_and_saving_keeps_existing_mod_data() {
        let world = tempfile::tempdir().unwrap();
        let directory = world.path().join("TeleportCommands");
        fs::create_dir(&directory).unwrap();
        let path = directory.join("storage.json");
        let original = serde_json::json!({
            "Players": [{"UUID": "other", "DefaultHome": "old", "Homes": [
                {"name": "old", "world": "minecraft:overworld", "x": -2, "y": 64, "z": 3, "extra": true}
            ], "future": 8}],
            "Warps": [{"name": "lobby"}],
            "metadata": "kept"
        });
        fs::write(&path, original.to_string()).unwrap();
        let store = Store::open(world.path()).unwrap();
        assert!(Store::open(world.path()).is_err());
        let new = Home::new(
            "one".to_owned(),
            [0, 63, 2],
            "minecraft:overworld".to_owned(),
        );
        assert!(store.add("me", new.clone(), |n| n == 1).unwrap());
        assert!(
            !store
                .add("me", new, |_| panic!("duplicate requested a default"))
                .unwrap()
        );
        drop(store);
        let store = Store::open(world.path()).unwrap();
        assert!(
            matches!(store.lookup("me", "").unwrap(), Lookup::Found(home) if home.name == "one" && home.z == 2)
        );
        let changed: Value = serde_json::from_reader(File::open(path).unwrap()).unwrap();
        assert_eq!(changed["Players"][0], original["Players"][0]);
        assert_eq!(changed["Warps"], original["Warps"]);
        assert_eq!(changed["metadata"], original["metadata"]);
    }

    #[test]
    fn failed_commit_preserves_visible_state_and_can_be_retried() {
        let world = tempfile::tempdir().unwrap();
        let store = Store::open(world.path()).unwrap();
        let existing = Home::new("safe".into(), [0, 63, 2], "minecraft:overworld".into());
        store.add("other", existing, |n| n == 1).unwrap();
        let path = store.directory.join("storage.json");
        let backup = store.directory.join("previous.json");
        fs::rename(&path, &backup).unwrap();
        fs::create_dir(&path).unwrap();
        let new = Home::new("new".into(), [0, 63, -2], "minecraft:overworld".into());
        assert!(store.add("me", new.clone(), |n| n == 1).is_err());
        assert!(matches!(
            store.lookup("other", "").unwrap(),
            Lookup::Found(_)
        ));
        assert!(matches!(store.lookup("me", "").unwrap(), Lookup::NoPlayer));
        fs::remove_dir(&path).unwrap();
        fs::rename(backup, path).unwrap();
        assert!(store.add("me", new, |n| n == 1).unwrap());
    }
}

mod bukkit;
mod bytecode;
mod clumps;
mod command_blocker;
mod cooking_pot;
mod energy;
mod fabric_mixins;
mod flow;
mod homes;
mod native;
mod safe_position;
mod solid_fuel;
mod world_spawn;

pub use bukkit::{BukkitDescriptor, BukkitEvent, BukkitPriority, PreparedBukkit, prepare_bukkit};
pub use clumps::{PreparedClumps, prepare_clumps};
pub use command_blocker::{CommandFilterMode, PreparedCommandBlocker, prepare_command_blocker};
pub use cooking_pot::{
    AppleCider, CookingProgress, CookingRecipe, CookingRecipes, CookingStack, CookingUpdate,
    MealOutput, PotItem, PreparedCookingPot, prepare_cooking_pot,
};
pub use energy::cable::{PreparedCableTick, prepare_cable_tick};
pub use energy::{PreparedEnergyTransfer, prepare_energy_transfer};
pub use homes::{PreparedHomes, prepare_homes};
pub use safe_position::{BlockSample, PreparedSafePosition, prepare_safe_position};
pub use solid_fuel::{
    GeneratorFuel, GeneratorTick, PreparedSolidFuel, RebornPowerMode, TransferSlot,
    prepare_solid_fuel,
};
pub use world_spawn::{PreparedWorldSpawn, WorldSpawnAction, prepare_world_spawn};

use crate::Result;
use cranelift_codegen::isa::TargetIsa;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Seek},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, OnceLock},
};

#[cfg(test)]
mod tests;

pub struct Execution {
    pub value: Option<[i32; 3]>,
    pub module: PathBuf,
    pub cache_hit: bool,
}

pub struct PreparedModule {
    native: native::CompiledMethod,
    pub module: PathBuf,
    pub cache_hit: bool,
}

impl PreparedModule {
    pub fn invoke(&self, input: Option<[f64; 3]>) -> Result<Option<[i32; 3]>> {
        self.native.invoke(input)
    }
}

pub fn execute(jar: &Path, cache: &Path, input: Option<[f64; 3]>) -> Result<Execution> {
    let prepared = prepare(jar, cache)?;
    Ok(Execution {
        value: prepared.invoke(input)?,
        module: prepared.module,
        cache_hit: prepared.cache_hit,
    })
}

pub fn prepare(jar: &Path, cache: &Path) -> Result<PreparedModule> {
    let (native, module, cache_hit) = prepare_cached(
        jar,
        cache,
        b"teleport-block-position",
        compile_only(|file| bytecode::read_class(file)),
        |class, target| native::emit(&bytecode::translate(class)?, target),
        |path, _| native::CompiledMethod::load(path),
    )?;
    Ok(PreparedModule {
        native,
        module,
        cache_hit,
    })
}

fn compile_only(
    read: impl FnOnce(&mut File) -> Result<Vec<u8>>,
) -> impl FnOnce(&mut File, bool) -> Result<Vec<u8>> {
    |archive, cache_hit| {
        if cache_hit {
            Ok(Vec::new())
        } else {
            read(archive)
        }
    }
}

fn prepare_cached<T>(
    jar: &Path,
    cache: &Path,
    profile: &[u8],
    read_class: impl FnOnce(&mut File, bool) -> Result<Vec<u8>>,
    emit: impl FnOnce(&[u8], Arc<dyn TargetIsa>) -> Result<Vec<u8>>,
    load: impl FnOnce(&Path, &[u8]) -> Result<T>,
) -> Result<(T, PathBuf, bool)> {
    let mut archive = File::open(jar)?;
    let original_metadata = archive.metadata()?;
    let jar_hash = digest(&mut archive)?;
    archive.rewind()?;
    let target = native::target()?;

    static COMPILER_PREFIX: OnceLock<Sha256> = OnceLock::new();
    let mut key = COMPILER_PREFIX
        .get_or_init(|| {
            let mut hash = Sha256::new();
            hash.update(native::ABI_VERSION.to_le_bytes());
            hash.update(include_bytes!("../../Cargo.lock"));
            hash.update(include_bytes!("bytecode.rs"));
            hash.update(include_bytes!("native.rs"));
            hash.update(include_bytes!("mod.rs"));
            hash
        })
        .clone();
    key.update(Sha256::digest(profile));
    // The complete original archive also covers every derived class and embedded JAR.
    key.update(jar_hash.as_bytes());
    key.update(target.flags().to_string());
    key.update(target.triple().to_string());
    for flag in target.isa_flags() {
        key.update(flag.to_string());
    }
    let key = digest_hex(key);

    let directory = cache.join(&key);
    let existing_entry = directory
        .try_exists()?
        .then(|| open_cache_entry(&directory, &key))
        .transpose()?;
    let cache_hit = existing_entry.as_ref().is_some_and(|(_, _, hit)| *hit);
    let class = read_class(&mut archive, cache_hit)?;
    let metadata = archive.metadata()?;
    // Replace an installed JAR atomically. In-place edits observed during hashing or
    // class extraction must not publish code or metadata under the earlier fingerprint.
    if metadata.len() != original_metadata.len()
        || (metadata.mtime(), metadata.mtime_nsec())
            != (original_metadata.mtime(), original_metadata.mtime_nsec())
        || (metadata.ctime(), metadata.ctime_nsec())
            != (original_metadata.ctime(), original_metadata.ctime_nsec())
    {
        return Err(format!(
            "El JAR cambió durante la preparación AOT: {}",
            jar.display()
        )
        .into());
    }
    let (directory, _lock, cache_hit) = match existing_entry {
        Some(entry) => entry,
        None => {
            fs::create_dir_all(&directory)?;
            // Another process may have published the same module while we read its input.
            open_cache_entry(&directory, &key)?
        }
    };
    let module = directory.join("module.so");
    if !cache_hit {
        let generated = emit(&class, target)?;
        let staging = tempfile::tempdir_in(&directory)?;
        let object = staging.path().join("module.o");
        let library = staging.path().join("module.so");
        fs::write(&object, generated)?;
        let status = Command::new("cc")
            .args(["-shared", "-Wl,-z,defs", "-o"])
            .arg(&library)
            .arg(&object)
            .arg("-lm")
            .status()?;
        if !status.success() {
            return Err(format!("No se pudo enlazar el módulo AOT ({status})").into());
        }
        let hash = digest(File::open(&library)?)?;
        let declaration = staging.path().join("manifest");
        fs::write(&declaration, manifest_text(&key, &hash))?;
        fs::rename(library, &module)?;
        fs::rename(declaration, directory.join("manifest"))?;
    }

    Ok((load(&module, &class)?, module, cache_hit))
}

fn open_cache_entry(directory: &Path, key: &str) -> Result<(PathBuf, File, bool)> {
    let directory = directory.canonicalize()?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(directory.join(".lock"))?;
    lock.lock()?;
    let hit = has_valid_artifact(
        &directory.join("module.so"),
        &directory.join("manifest"),
        key,
    )?;
    Ok((directory, lock, hit))
}

fn has_valid_artifact(library: &Path, manifest: &Path, key: &str) -> Result<bool> {
    let files = fs::read_to_string(manifest).and_then(|data| Ok((data, File::open(library)?)));
    match files {
        Ok((data, artifact)) => Ok(data == manifest_text(key, &digest(artifact)?)),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::InvalidData
            ) =>
        {
            Ok(false)
        }
        Err(error) => Err(error.into()),
    }
}

fn manifest_text(key: &str, module_hash: &str) -> String {
    format!(
        "abi={}\nkey={key}\nsha256={module_hash}\n",
        native::ABI_VERSION
    )
}

fn digest(mut source: impl Read) -> io::Result<String> {
    let mut hash = Sha256::new();
    let mut buffer = [0; 32 * 1024];
    loop {
        let size = source.read(&mut buffer)?;
        if size == 0 {
            break;
        }
        hash.update(&buffer[..size]);
    }
    Ok(digest_hex(hash))
}

fn digest_hex(hash: Sha256) -> String {
    use std::fmt::Write;

    let mut output = String::with_capacity(64);
    for byte in hash.finalize() {
        write!(output, "{byte:02x}").expect("writing to String cannot fail");
    }
    output
}

pub fn print_execution(jar: &Path, cache: &Path, input: Option<[f64; 3]>) -> Result<()> {
    let run = execute(jar, cache, input)?;
    match run.value {
        Some([x, y, z]) => println!("{x},{y},{z}"),
        None => println!("NullPointerException"),
    }
    let cache = if run.cache_hit {
        "reutilizado"
    } else {
        "compilado"
    };
    eprintln!("Módulo AOT {cache} en {}", run.module.display());
    Ok(())
}

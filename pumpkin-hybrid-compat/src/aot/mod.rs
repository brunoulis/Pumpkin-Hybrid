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
    CookingProgress, CookingRecipe, CookingRecipes, CookingStack, CookingUpdate, MealOutput,
    PotItem, PreparedCookingPot, prepare_cooking_pot,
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
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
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
        bytecode::read_class,
        |class, target| native::emit(&bytecode::translate(class)?, target),
        |path, _| native::CompiledMethod::load(path),
    )?;
    Ok(PreparedModule {
        native,
        module,
        cache_hit,
    })
}

fn prepare_cached<T>(
    jar: &Path,
    cache: &Path,
    profile: &[u8],
    read_class: impl FnOnce(File) -> Result<Vec<u8>>,
    emit: impl FnOnce(&[u8], Arc<dyn TargetIsa>) -> Result<Vec<u8>>,
    load: impl FnOnce(&Path, &[u8]) -> Result<T>,
) -> Result<(T, PathBuf, bool)> {
    let mut archive = File::open(jar)?;
    let jar_hash = digest(&mut archive)?;
    archive.rewind()?;
    let class = read_class(archive)?;
    let target = native::target()?;

    let mut key = Sha256::new();
    key.update(native::ABI_VERSION.to_le_bytes());
    key.update(include_bytes!("../../Cargo.lock"));
    key.update(Sha256::digest(profile));
    key.update(include_bytes!("bytecode.rs"));
    key.update(include_bytes!("native.rs"));
    key.update(include_bytes!("mod.rs"));
    key.update(jar_hash.as_bytes());
    key.update(Sha256::digest(&class));
    key.update(target.flags().to_string());
    key.update(target.triple().to_string());
    for flag in target.isa_flags() {
        key.update(flag.to_string());
    }
    let key = digest_hex(key);

    fs::create_dir_all(cache)?;
    let directory = cache.canonicalize()?.join(&key);
    fs::create_dir_all(&directory)?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(directory.join(".lock"))?;
    lock.lock()?;

    let module = directory.join("module.so");
    let manifest = directory.join("manifest");
    let cache_hit = has_valid_artifact(&module, &manifest, &key)?;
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
        fs::rename(declaration, &manifest)?;
    }

    Ok((load(&module, &class)?, module, cache_hit))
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

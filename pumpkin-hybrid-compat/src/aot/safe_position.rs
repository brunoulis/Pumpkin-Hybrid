mod compiler;

use super::{bytecode, native, prepare_cached};
use crate::Result;
use cafebabe::{
    ClassFile, MethodAccessFlags, MethodInfo,
    bytecode::Opcode,
    constant_pool::{LiteralConstant, Loadable},
};
use std::{
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
};

const SYMBOL: &str = "pumpkin_aot_safe_block_pos";
const SEARCH: &str = "getSafeBlockPos";
const CHECK: &str = "isBlockPosSafe";
const SEARCH_DESCRIPTOR: &str =
    "(Lnet/minecraft/core/BlockPos;Lnet/minecraft/server/level/ServerLevel;)Ljava/util/Optional;";
const CHECK_DESCRIPTOR: &str =
    "(Lnet/minecraft/core/BlockPos;Lnet/minecraft/server/level/ServerLevel;)Z";
const BLOCK_POS: &str = "net/minecraft/core/BlockPos";
const LEVEL: &str = "net/minecraft/server/level/ServerLevel";
const BLOCK_STATE: &str = "net/minecraft/world/level/block/state/BlockState";
const BLOCK: &str = "net/minecraft/world/level/block/Block";
const SHAPE: &str = "net/minecraft/world/phys/shapes/VoxelShape";
const DESCRIPTIONS: &str = "block.minecraft.";

/// A snapshot of the two vanilla block properties used by the compiled Java method.
#[derive(Clone, Copy)]
pub struct BlockSample {
    pub name: &'static str,
    pub collision_empty: bool,
}

type ReadBlock = unsafe extern "C" fn(*mut c_void, i32, i32, i32) -> i32;
type Search = unsafe extern "C" fn(*mut c_void, ReadBlock, i32, i32, i32, *mut i32) -> i32;

struct Loaded {
    search: Search,
    names: Vec<String>,
    _library: libloading::Library,
}

pub struct PreparedSafePosition {
    loaded: Loaded,
    pub module: PathBuf,
    pub cache_hit: bool,
}

impl PreparedSafePosition {
    /// `read` supplies the block properties at the time of each original Java world read.
    /// Returning `None` stops the search because a required block is unavailable.
    pub fn find<F>(&self, origin: [i32; 3], read: F) -> Result<Option<[i32; 3]>>
    where
        F: FnMut([i32; 3]) -> Option<BlockSample>,
    {
        let [x, y, z] = origin;
        let mut output = [0; 3];
        let mut context = ReadContext {
            names: &self.loaded.names,
            read,
        };
        // SAFETY: the ELF was generated and ABI-checked by this crate. It calls the supplied
        // function synchronously and only writes three i32 values into output on success.
        let status = unsafe {
            (self.loaded.search)(
                (&mut context as *mut ReadContext<'_, F>).cast(),
                read_block::<F>,
                x,
                y,
                z,
                output.as_mut_ptr(),
            )
        };
        match status {
            1 => Ok(Some(output)),
            0 => Ok(None),
            -1 => Err("La búsqueda AOT necesita un bloque que Pumpkin no tiene disponible".into()),
            -2 => Err("La búsqueda AOT superó el límite de ejecución".into()),
            -3 => Err("Falló la consulta de bloque del host AOT".into()),
            -4 => Err("La forma de colisión debe usar la posición consultada".into()),
            _ => Err(format!("Estado desconocido en la búsqueda AOT: {status}").into()),
        }
    }
}

struct ReadContext<'a, F> {
    names: &'a [String],
    read: F,
}

unsafe extern "C" fn read_block<F>(context: *mut c_void, x: i32, y: i32, z: i32) -> i32
where
    F: FnMut([i32; 3]) -> Option<BlockSample>,
{
    // SAFETY: find passes an exclusive, live ReadContext<F> for synchronous use.
    let context = unsafe { &mut *context.cast::<ReadContext<'_, F>>() };
    let sampled = catch_unwind(AssertUnwindSafe(|| (context.read)([x, y, z])));
    let sample = match sampled {
        Ok(Some(sample)) => sample,
        Ok(None) => return -1,
        Err(_) => return -3,
    };
    let id = context
        .names
        .iter()
        .position(|name| name == sample.name)
        .map_or(0, |index| (index + 1) as i32);
    (id << 1) | i32::from(sample.collision_empty)
}

pub fn prepare_safe_position(jar: &Path, cache: &Path) -> Result<PreparedSafePosition> {
    let (loaded, module, cache_hit) = prepare_cached(
        jar,
        cache,
        concat!(
            include_str!("safe_position.rs"),
            include_str!("safe_position/compiler.rs"),
            include_str!("flow.rs")
        )
        .as_bytes(),
        |file, _| bytecode::read_class(file),
        compiler::emit,
        |path, bytes| {
            let class = cafebabe::parse_class(bytes)?;
            let (names, _) = names(&class, method(&class, CHECK, CHECK_DESCRIPTOR)?)?;
            let library = native::load_library(path)?;
            // SAFETY: compiler::emit defines SYMBOL with the Search signature.
            let search = unsafe { *library.get::<Search>(SYMBOL.as_bytes())? };
            Ok(Loaded {
                search,
                names,
                _library: library,
            })
        },
    )?;
    Ok(PreparedSafePosition {
        loaded,
        module,
        cache_hit,
    })
}

fn method<'a, 'b>(
    class: &'a ClassFile<'b>,
    name: &str,
    descriptor: &str,
) -> Result<&'a MethodInfo<'b>> {
    if &*class.this_class != bytecode::CLASS
        || class.major_version != 69
        || class.minor_version != 0
        || class.super_class.as_deref() != Some("java/lang/Object")
        || !class.interfaces.is_empty()
    {
        return Err("Clase tools fuera del perfil AOT Java 25".into());
    }
    class
        .methods
        .iter()
        .find(|method| {
            method.name == name
                && method.descriptor.to_string() == descriptor
                && method.access_flags.contains(MethodAccessFlags::STATIC)
                && !method.access_flags.intersects(
                    MethodAccessFlags::SYNCHRONIZED
                        | MethodAccessFlags::NATIVE
                        | MethodAccessFlags::ABSTRACT,
                )
        })
        .ok_or_else(|| {
            format!(
                "Falta {}.{name}{descriptor} en el perfil AOT",
                bytecode::CLASS
            )
            .into()
        })
}

fn string_literal<'a>(opcode: &'a Opcode<'_>) -> Option<&'a str> {
    match opcode {
        Opcode::Ldc(Loadable::LiteralConstant(LiteralConstant::String(value)))
        | Opcode::LdcW(Loadable::LiteralConstant(LiteralConstant::String(value))) => Some(value),
        _ => None,
    }
}

fn names(class: &ClassFile<'_>, check: &MethodInfo<'_>) -> Result<(Vec<String>, usize)> {
    let Some(literals) = bytecode::literal_set(class)? else {
        return Err("Falta el conjunto de bloques peligrosos en tools.<clinit>".into());
    };
    if literals.field != "unsafeCollisionFreeBlocks" {
        return Err("Campo estático incompatible en tools.<clinit>".into());
    }
    let instructions = bytecode::code_body(check)?
        .bytecode
        .as_ref()
        .ok_or("Falta bytecode de isBlockPosSafe")?;
    let unsafe_count = literals.values.len();
    let mut names = Vec::new();
    for entry in literals.values.into_iter().chain(
        instructions
            .opcodes
            .iter()
            .filter_map(|(_, op)| string_literal(op)),
    ) {
        let name = entry
            .strip_prefix(DESCRIPTIONS)
            .filter(|n| !n.is_empty())
            .ok_or_else(|| format!("Descripción de bloque fuera del perfil AOT: {entry}"))?;
        if !names.iter().any(|existing| existing == name) {
            if names.len() == 64 {
                return Err("Demasiadas descripciones de bloque en isBlockPosSafe".into());
            }
            names.push(name.to_owned());
        }
    }
    Ok((names, unsafe_count))
}

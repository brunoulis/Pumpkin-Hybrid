//! The server's side of a general module: it loads `module.so`, fills the table of its host
//! slots with one dispatcher and calls the exports. The server names its objects by handles;
//! the module sees each as one wrapper `[FOREIGN id, handle]`, kept for the process, so `==`
//! is Java's identity. Strings cross with the module's layout and live until the call ends.

use crate::Result;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock, PoisonError};

/// A slot of the module's host table: the class, name and descriptor the module calls.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct HostSlot {
    pub class: String,
    pub name: String,
    pub descriptor: String,
}

/// What the server answers a slot with: the slot, the receiver's handle (`None` for `null`
/// and for statics) and the raw argument words. It returns the raw result word, or `None` for
/// a slot it does not model, which the module reports as `UNSUPPORTED`.
pub type Dispatch = dyn Fn(&HostSlot, Option<u64>, &[i64]) -> Option<i64> + Send + Sync;

/// The module's status for an operation the server does not model.
const UNSUPPORTED: i32 = 11;

struct Runtime {
    slots: Vec<HostSlot>,
    string_id: i64,
    foreign_id: i64,
    dispatch: Box<Dispatch>,
    wrappers: Mutex<HashMap<u64, Box<[i64; 2]>>>,
    strings: Mutex<Vec<Box<[u64]>>>,
}

// shortcut: one general module with host slots per process, the one the server installs first;
// a second one would need its own trampolines.
static RUNTIME: OnceLock<Runtime> = OnceLock::new();

/// A loaded general module.
pub struct GeneralModule {
    library: libloading::Library,
    exports: HashMap<(String, String, String), String>,
}

fn tsv(path: &Path) -> Result<Vec<Vec<String>>> {
    Ok(std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(|line| line.split('\t').map(ToOwned::to_owned).collect())
        .collect())
}

impl GeneralModule {
    /// Loads the module of `general_cached` and serves its host slots with `dispatch`.
    pub fn load(directory: &Path, dispatch: Box<Dispatch>) -> Result<Self> {
        let library = super::native::load_library(&directory.join("module.so"))?;
        let mut exports = HashMap::new();
        for row in tsv(&directory.join("manifest.tsv"))? {
            if let [symbol, class, name, descriptor] = row.as_slice() {
                exports.insert(
                    (class.clone(), name.clone(), descriptor.clone()),
                    symbol.clone(),
                );
            }
        }
        let mut slots = Vec::new();
        for row in tsv(&directory.join("host.tsv"))? {
            if let [_, class, name, descriptor] = row.as_slice() {
                slots.push(HostSlot {
                    class: class.clone(),
                    name: name.clone(),
                    descriptor: descriptor.clone(),
                });
            }
        }
        // SAFETY: the module exports these symbols with these types.
        let (string_id, foreign_id, table) = unsafe {
            let string_id: libloading::Symbol<'_, *const i64> =
                library.get(b"pumpkin_aot_string_id")?;
            let foreign_id: libloading::Symbol<'_, *const i64> =
                library.get(b"pumpkin_aot_foreign_id")?;
            let table: libloading::Symbol<'_, *mut usize> = library.get(b"pumpkin_aot_host")?;
            (**string_id, **foreign_id, *table)
        };
        for (index, slot) in slots.iter().enumerate() {
            let arguments = parameter_count(&slot.descriptor);
            let function = trampoline(arguments)
                .ok_or_else(|| format!("{}.{}: demasiados argumentos", slot.class, slot.name))?;
            // SAFETY: the table has one word per slot of `host.tsv`.
            unsafe { table.add(index).write(function) };
        }
        if !slots.is_empty() {
            RUNTIME
                .set(Runtime {
                    slots,
                    string_id,
                    foreign_id,
                    dispatch,
                    wrappers: Mutex::new(HashMap::new()),
                    strings: Mutex::new(Vec::new()),
                })
                .map_err(|_| "ya hay un módulo general con clases del servidor")?;
        }
        Ok(Self { library, exports })
    }

    /// Whether the module compiled the method.
    pub fn has(&self, class: &str, name: &str, descriptor: &str) -> bool {
        self.exports
            .contains_key(&(class.to_owned(), name.to_owned(), descriptor.to_owned()))
    }

    /// Calls a compiled method with raw argument words, `this` first: its status (0 when it
    /// returned) and result word. The call's strings are released after it.
    pub fn call(
        &self,
        class: &str,
        name: &str,
        descriptor: &str,
        arguments: &[i64],
    ) -> Result<(i32, i64)> {
        type Entry = unsafe extern "C" fn(*const i64, *mut i64) -> i32;
        let symbol = self
            .exports
            .get(&(class.to_owned(), name.to_owned(), descriptor.to_owned()))
            .ok_or_else(|| format!("{class}.{name}{descriptor} sin compilar"))?;
        // SAFETY: the symbol comes from the manifest and takes this ABI.
        let entry: libloading::Symbol<'_, Entry> = unsafe { self.library.get(symbol.as_bytes())? };
        let mut out = 0_i64;
        // SAFETY: one word per parameter of the compiled method.
        let status = unsafe { entry(arguments.as_ptr(), &raw mut out) };
        if let Some(runtime) = RUNTIME.get() {
            runtime
                .strings
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clear();
        }
        Ok((status, out))
    }
}

/// The wrapper the module sees for a server handle.
pub fn wrap(handle: u64) -> i64 {
    let Some(runtime) = RUNTIME.get() else {
        return 0;
    };
    let mut wrappers = runtime
        .wrappers
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let wrapper = wrappers
        .entry(handle)
        .or_insert_with(|| Box::new([runtime.foreign_id, handle as i64]));
    wrapper.as_ptr() as i64
}

/// The handle of a wrapper word, `None` for `null` and for a module object, which an
/// `Object` argument may be.
pub fn handle_of(word: i64) -> Option<u64> {
    let foreign_id = RUNTIME.get()?.foreign_id;
    // SAFETY: the module passes object pointers, whose first word is the class id; the
    // wrappers `wrap` made have the handle next.
    (word != 0 && unsafe { *(word as *const i64) } == foreign_id)
        .then(|| unsafe { *((word + 8) as *const i64) } as u64)
}

/// The text of a module string word, `None` for `null`.
pub fn read_string(word: i64) -> Option<String> {
    if word == 0 {
        return None;
    }
    // SAFETY: the module passes its strings, whose layout `string` mirrors.
    unsafe {
        let array = *((word + 8) as *const i64);
        let length = *(array as *const i32) as usize;
        let units = std::slice::from_raw_parts((array + 8) as *const u16, length);
        Some(String::from_utf16_lossy(units))
    }
}

/// A string for the module, alive until the call ends.
pub fn string(text: &str) -> i64 {
    let Some(runtime) = RUNTIME.get() else {
        return 0;
    };
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut words = vec![0_u64; 3 + units.len().div_ceil(4)];
    let base = words.as_mut_ptr();
    words[0] = runtime.string_id as u64;
    // SAFETY: the array starts at word 2 of this allocation, which the box keeps alive.
    words[1] = unsafe { base.add(2) } as u64;
    words[2] = (units.len() as u64) | ((super::general::char_tag() as u64) << 32);
    let bytes = words.as_mut_ptr().cast::<u16>();
    for (index, unit) in units.iter().enumerate() {
        // SAFETY: the units fit in the words after the header.
        unsafe { bytes.add(12 + index).write(*unit) };
    }
    let boxed = words.into_boxed_slice();
    let pointer = boxed.as_ptr() as i64;
    runtime
        .strings
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(boxed);
    pointer
}

fn parameter_count(descriptor: &str) -> usize {
    let inner = descriptor
        .strip_prefix('(')
        .and_then(|rest| rest.split_once(')'))
        .map_or("", |(parameters, _)| parameters);
    let mut count = 0;
    let mut bytes = inner.bytes();
    while let Some(mut byte) = bytes.next() {
        while byte == b'[' {
            let Some(next) = bytes.next() else { break };
            byte = next;
        }
        if byte == b'L' {
            bytes.by_ref().find(|&b| b == b';');
        }
        count += 1;
    }
    count
}

fn dispatch(slot: i64, receiver: i64, arguments: &[i64], status: i64) -> i64 {
    let answer = RUNTIME.get().and_then(|runtime| {
        let slot = runtime.slots.get(slot as usize)?;
        (runtime.dispatch)(slot, handle_of(receiver), arguments)
    });
    answer.unwrap_or_else(|| {
        // SAFETY: the module passes its status word, which it checks after the call.
        unsafe { (status as *mut i32).write(UNSUPPORTED) };
        0
    })
}

macro_rules! trampoline {
    ($name:ident, $($argument:ident),*) => {
        extern "C" fn $name(
            slot: i64,
            receiver: i64,
            $($argument: i64,)*
            status: i64,
            _: i64,
        ) -> i64 {
            dispatch(slot, receiver, &[$($argument),*], status)
        }
    };
}

extern "C" fn host_0(slot: i64, receiver: i64, status: i64, _: i64) -> i64 {
    dispatch(slot, receiver, &[], status)
}
trampoline!(host_1, a);
trampoline!(host_2, a, b);
trampoline!(host_3, a, b, c);
trampoline!(host_4, a, b, c, d);
trampoline!(host_5, a, b, c, d, e);
trampoline!(host_6, a, b, c, d, e, f);
trampoline!(host_7, a, b, c, d, e, f, g);
trampoline!(host_8, a, b, c, d, e, f, g, h);

fn trampoline(arguments: usize) -> Option<usize> {
    Some(match arguments {
        0 => host_0 as *const () as usize,
        1 => host_1 as *const () as usize,
        2 => host_2 as *const () as usize,
        3 => host_3 as *const () as usize,
        4 => host_4 as *const () as usize,
        5 => host_5 as *const () as usize,
        6 => host_6 as *const () as usize,
        7 => host_7 as *const () as usize,
        8 => host_8 as *const () as usize,
        _ => return None,
    })
}

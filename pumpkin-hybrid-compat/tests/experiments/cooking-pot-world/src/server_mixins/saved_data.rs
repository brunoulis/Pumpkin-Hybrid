//! Code mods' `SavedData` (see `SavedDataStore` in the library): each level keeps a mod's data
//! by its type's id, read from the level's `data/<namespace>/<path>.dat` with the type's codec
//! when first asked for, and written back with it, as vanilla's files, when the server stops.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};

use pumpkin_core::world::World;
use pumpkin_hybrid_compat::aot::general_runtime::{GeneralModule, read_string};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::tag::NbtTag;

use super::{Object, add, argument, warn};

/// A level's data of one type: the module's object and the type's codec.
struct Saved {
    world: Arc<World>,
    key: String,
    data: i64,
    codec: i64,
}

// SAFETY of the words: the data and the codec are made in the permanent arena (see `make`).
static SAVED_DATA: Mutex<Vec<Saved>> = Mutex::new(Vec::new());
/// The data objects whose `setDirty` told the server they changed since read or written.
static DIRTY: Mutex<BTreeSet<i64>> = Mutex::new(BTreeSet::new());

/// The file of a type's data in a level, as vanilla names it by the type's id.
fn file(world: &World, key: &str) -> PathBuf {
    let (namespace, path) = key.split_once(':').unwrap_or(("minecraft", key));
    world
        .level
        .level_folder
        .dim_folder
        .join("data")
        .join(namespace)
        .join(format!("{path}.dat"))
}

/// The fields of a mod's record codec and the function that makes the record of their values,
/// as its `RecordCodecBuilder` function builds them.
fn shape(module: &GeneralModule, codec: i64) -> Option<(Rc<Vec<(Rc<str>, i64)>>, i64)> {
    let Some(Object::RecordCodec(function)) = argument(codec) else {
        return None;
    };
    let (0, built) = module.run_lambda(function, &[add(Object::Inert)])?.ok()? else {
        return None;
    };
    match argument(built)? {
        Object::RecordShape(fields, make) => Some((fields, make)),
        _ => None,
    }
}

/// The record a codec reads from a file's `data`; `None`, as vanilla's failed read, when a
/// field is missing.
fn decode(module: &GeneralModule, codec: i64, data: &NbtCompound) -> Option<i64> {
    let (fields, make) = shape(module, codec)?;
    // shortcut: every field is a `CompoundTag.CODEC` one, the only codec the fields take yet.
    let values: Option<Vec<i64>> = fields
        .iter()
        .map(|(name, _)| {
            let child = data.get_compound(name)?.clone();
            Some(add(Object::Compound(Rc::new(std::cell::RefCell::new(child)))))
        })
        .collect();
    match module.run_lambda(make, &values?)?.ok()? {
        (0, record) if record != 0 => Some(record),
        _ => None,
    }
}

/// What a codec writes of a record, its getters' values by the fields' names.
fn encode(module: &GeneralModule, codec: i64, record: i64) -> Option<NbtCompound> {
    let (fields, _) = shape(module, codec)?;
    let mut out = NbtCompound::new();
    for (name, getter) in fields.iter() {
        let (0, value) = module.run_lambda(*getter, &[record])?.ok()? else {
            return None;
        };
        let Some(Object::Compound(tag)) = argument(value) else {
            return None;
        };
        out.child_tags
            .insert(name.as_ref().into(), NbtTag::Compound(tag.borrow().clone()));
    }
    Some(out)
}

/// Writes each level's data that changed, as vanilla saves it when the server stops.
// shortcut: written only at the stop, not at each autosave; upgrade when a crash must keep it.
pub(super) fn save(module: &GeneralModule) {
    let saved: Vec<(Arc<World>, String, i64, i64)> = SAVED_DATA
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .map(|saved| (saved.world.clone(), saved.key.clone(), saved.data, saved.codec))
        .collect();
    for (world, key, data, codec) in saved {
        if !DIRTY.lock().unwrap_or_else(PoisonError::into_inner).remove(&data) {
            continue;
        }
        let written = super::together(|| {
            let mut root = NbtCompound::new();
            root.put_compound("data", encode(module, codec, data)?);
            root.put_int("DataVersion", pumpkin_core::entity::player::DATA_VERSION);
            let path = file(&world, &key);
            Some(
                std::fs::create_dir_all(path.parent()?)
                    .map_err(|error| error.to_string())
                    .and_then(|()| {
                        let bytes = pumpkin_nbt::nbt_compress::write_gzip_compound_tag_to_bytes(root)
                            .map_err(|error| error.to_string())?;
                        std::fs::write(&path, bytes).map_err(|error| error.to_string())
                    }),
            )
        });
        match written {
            Some(Ok(())) => {}
            Some(Err(error)) => warn(&format!("SavedData {key}: no se pudo escribir: {error}")),
            None => warn(&format!("SavedData {key}: el codec no lo codificó")),
        }
    }
}

/// The calls on a level's data storage and on the pieces of a mod's record codec.
pub(super) fn serve(
    module: &GeneralModule,
    class: &str,
    name: &str,
    this: Option<&Object>,
    arguments: &[i64],
) -> Option<Option<i64>> {
    let answer = match (class, name, this) {
        ("ServerLevel", "getDataStorage", Some(Object::World(world))) => {
            add(Object::DataStorage(world.clone()))
        }
        ("SavedDataStorage", "find", Some(Object::DataStorage(world))) => {
            let key = read_string(arguments[0])?;
            SAVED_DATA
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .iter()
                .find(|saved| Arc::ptr_eq(&saved.world, world) && saved.key == key)
                .map_or(0, |saved| saved.data)
        }
        // The level's data of a type, made in the permanent arena as the level keeps it: what
        // its file holds, read with the type's codec, else the type's constructor's; a file the
        // codec does not read is left for a new one, as vanilla does.
        ("SavedDataStorage", "make", Some(Object::DataStorage(world))) => {
            let (key, codec, constructor) = (read_string(arguments[0])?, arguments[1], arguments[2]);
            let path = file(world, &key);
            let made = module
                .in_permanent_arena(|| {
                    let read = std::fs::read(&path).ok().and_then(|bytes| {
                        let read = pumpkin_nbt::nbt_compress::read_gzip_compound_tag(
                            std::io::Cursor::new(bytes),
                        )
                        .ok()
                        .and_then(|root| decode(module, codec, root.get_compound("data")?));
                        if read.is_none() {
                            warn(&format!("SavedData {key}: no se pudo leer {}", path.display()));
                        }
                        read
                    });
                    read.or_else(|| match module.run_lambda(constructor, &[])?.ok()? {
                        (0, made) if made != 0 => Some(made),
                        _ => None,
                    })
                })
                .ok()??;
            pumpkin_hybrid_compat::aot::general_runtime::retain();
            SAVED_DATA
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(Saved { world: world.clone(), key, data: made, codec });
            made
        }
        // `SavedData.setDirty`, which the library's model tells the server.
        ("SavedDataStorage", "dirty", None) => {
            let mut dirty = DIRTY.lock().unwrap_or_else(PoisonError::into_inner);
            if arguments[1] != 0 {
                dirty.insert(arguments[0]);
            } else {
                dirty.remove(&arguments[0]);
            }
            0
        }
        // The codec of a mod's record: kept, as its function only runs to encode or decode.
        ("RecordCodecBuilder", "create", _) => add(Object::RecordCodec(arguments[0])),
        (_, "fieldOf", Some(Object::CompoundCodec)) => {
            add(Object::CompoundField(read_string(arguments[0])?.into()))
        }
        (_, "forGetter", Some(Object::CompoundField(field))) => {
            add(Object::RecordField(field.clone(), arguments[0]))
        }
        ("RecordCodecBuilder$Instance", "group", _) => {
            let fields: Option<Vec<(Rc<str>, i64)>> = arguments
                .iter()
                .map(|&word| match argument(word)? {
                    Object::RecordField(field, getter) => Some((field, getter)),
                    _ => None,
                })
                .collect();
            add(Object::RecordFields(Rc::new(fields?)))
        }
        (_, "apply", Some(Object::RecordFields(fields))) => {
            add(Object::RecordShape(fields.clone(), *arguments.get(1)?))
        }
        _ => return None,
    };
    Some(Some(answer))
}

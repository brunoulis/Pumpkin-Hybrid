use super::{
    bytecode::{code_body, matches_member, read_entry},
    digest, native, prepare_cached,
};
use crate::Result;
use cafebabe::{
    ClassAccessFlags, ClassFile, MethodAccessFlags, MethodInfo,
    attributes::{AnnotationElementValue, AttributeData},
    bytecode::Opcode,
    constant_pool::MemberRef,
};
use std::path::{Path, PathBuf};

const CLASS: &str = "com/hnojoinmessage/HNoJoinMessage";
const CLASS_ENTRY: &str = "com/hnojoinmessage/HNoJoinMessage.class";
const JAVA_PLUGIN: &str = "org/bukkit/plugin/java/JavaPlugin";
const DESCRIPTOR_HASH: &str = "60e1bd09c316e61fbcf780ad1a58f62cfdfa129fb3ffe0994486423ccbdfd354";
const JOIN_SYMBOL: &str = "pumpkin_aot_bukkit_join";
const QUIT_SYMBOL: &str = "pumpkin_aot_bukkit_quit";

#[derive(Clone, Copy)]
pub enum BukkitEvent {
    Join,
    Quit,
}

pub struct PreparedBukkit {
    callbacks: Callbacks,
    pub module: PathBuf,
    pub cache_hit: bool,
}

impl PreparedBukkit {
    pub fn suppresses(&self, event: BukkitEvent) -> Result<bool> {
        let callback = match event {
            BukkitEvent::Join => self.callbacks.join,
            BukkitEvent::Quit => self.callbacks.quit,
        };
        // SAFETY: load validated the ABI and retained the library that owns these functions.
        match unsafe { callback() } {
            0 => Ok(false),
            1 => Ok(true),
            status => Err(format!("Estado de evento Bukkit AOT desconocido: {status}").into()),
        }
    }
}

struct Callbacks {
    join: native::Status,
    quit: native::Status,
    _library: libloading::Library,
}

impl Callbacks {
    fn load(path: &Path) -> Result<Self> {
        let library = native::load_library(path)?;
        // SAFETY: prepare_bukkit emits both symbols as no-argument i32 functions.
        let (join, quit) = unsafe {
            (
                *library.get::<native::Status>(JOIN_SYMBOL.as_bytes())?,
                *library.get::<native::Status>(QUIT_SYMBOL.as_bytes())?,
            )
        };
        Ok(Self {
            join,
            quit,
            _library: library,
        })
    }
}

pub fn prepare_bukkit(jar: &Path, cache: &Path) -> Result<PreparedBukkit> {
    let (callbacks, module, cache_hit) = prepare_cached(
        jar,
        cache,
        include_bytes!("bukkit.rs"),
        |archive| {
            let mut archive = zip::ZipArchive::new(archive)?;
            if archive.file_names().any(|name| name == "paper-plugin.yml") {
                return Err("El perfil Bukkit AOT no admite paper-plugin.yml".into());
            }
            let descriptor = read_entry(&mut archive, "plugin.yml", 4096)?;
            // shortcut: the first profile pins the descriptor until Bukkit dependency resolution exists.
            if digest(descriptor.as_slice())? != DESCRIPTOR_HASH {
                return Err("Se esperaba plugin.yml de HNoJoinMessage 1.0.0".into());
            }
            if archive
                .file_names()
                .any(|name| name.ends_with(".class") && name != CLASS_ENTRY)
            {
                return Err("El perfil HNoJoinMessage admite una sola clase".into());
            }
            read_entry(&mut archive, CLASS_ENTRY, 64 * 1024)
        },
        |bytes, target| {
            let class = cafebabe::parse_class(bytes)?;
            let [join, quit] = translate(&class)?;
            let mut object = native::new_module(target)?;
            native::define_status(&mut object, JOIN_SYMBOL, i32::from(join))?;
            native::define_status(&mut object, QUIT_SYMBOL, i32::from(quit))?;
            Ok(object.finish().emit()?)
        },
        |path, _| Callbacks::load(path),
    )?;
    Ok(PreparedBukkit {
        callbacks,
        module,
        cache_hit,
    })
}

fn translate(class: &ClassFile<'_>) -> Result<[bool; 2]> {
    let expected_flags =
        ClassAccessFlags::PUBLIC | ClassAccessFlags::FINAL | ClassAccessFlags::SUPER;
    if &*class.this_class != CLASS
        || class.major_version != 52
        || class.minor_version != 0
        || class.access_flags != expected_flags
        || class.super_class.as_deref() != Some(JAVA_PLUGIN)
        || class.interfaces.len() != 1
        || &*class.interfaces[0] != "org/bukkit/event/Listener"
        || !class.fields.is_empty()
        || class.methods.len() != 5
    {
        return Err(format!("{CLASS}: clase fuera del perfil Bukkit AOT").into());
    }

    verify_lifecycle(class)?;
    Ok([
        translate_event(class, "onJoin", "PlayerJoinEvent", "setJoinMessage")?,
        translate_event(class, "onQuit", "PlayerQuitEvent", "setQuitMessage")?,
    ])
}

fn method<'a, 'bytes>(
    class: &'a ClassFile<'bytes>,
    name: &str,
    descriptor: &str,
) -> Result<&'a MethodInfo<'bytes>> {
    class
        .methods
        .iter()
        .find(|method| {
            method.name == name
                && method.descriptor.to_string() == descriptor
                && method.access_flags == MethodAccessFlags::PUBLIC
        })
        .ok_or_else(|| format!("{CLASS}: falta el método público {name}{descriptor}").into())
}

fn instructions<'a, 'bytes>(
    method: &'a MethodInfo<'bytes>,
    stack: u16,
    locals: u16,
) -> Result<&'a [(usize, Opcode<'bytes>)]> {
    let body = code_body(method).map_err(|error| format!("{CLASS}.{}: {error}", method.name))?;
    if body.max_stack < stack || body.max_locals < locals {
        return Err(format!(
            "{CLASS}.{}: pila o variables locales insuficientes",
            method.name
        )
        .into());
    }
    body.bytecode
        .as_ref()
        .map(|code| code.opcodes.as_slice())
        .ok_or_else(|| format!("{CLASS}.{}: falta el bytecode", method.name).into())
}

fn call(member: &MemberRef<'_>, class: &str, name: &str, signature: &str) -> bool {
    matches_member(member, class, signature) && member.name_and_type.name == name
}

fn verify_lifecycle(class: &ClassFile<'_>) -> Result<()> {
    use Opcode::{Aload, Invokeinterface, Invokespecial, Invokestatic, Invokevirtual, Return};

    let constructor = instructions(method(class, "<init>", "()V")?, 1, 1)?;
    match constructor {
        [(_, Aload(0)), (_, Invokespecial(init)), (_, Return)]
            if call(init, JAVA_PLUGIN, "<init>", "()V") => {}
        _ => return Err(format!("{CLASS}.<init>: inicialización fuera del perfil").into()),
    }

    let enable = instructions(method(class, "onEnable", "()V")?, 3, 1)?;
    const PLUGIN_MANAGER: &str = "org/bukkit/plugin/PluginManager";
    match enable {
        [
            (_, Aload(0)),
            (_, Invokevirtual(server)),
            (_, Invokeinterface(manager, 1)),
            (_, Aload(0)),
            (_, Aload(0)),
            (_, Invokeinterface(register, 3)),
            (_, Return),
        ] if call(server, CLASS, "getServer", "()Lorg/bukkit/Server;")
            && call(
                manager,
                "org/bukkit/Server",
                "getPluginManager",
                "()Lorg/bukkit/plugin/PluginManager;",
            )
            && call(
                register,
                PLUGIN_MANAGER,
                "registerEvents",
                "(Lorg/bukkit/event/Listener;Lorg/bukkit/plugin/Plugin;)V",
            ) => {}
        _ => return Err(format!("{CLASS}.onEnable: registro fuera del perfil").into()),
    }

    let disable = instructions(method(class, "onDisable", "()V")?, 1, 1)?;
    match disable {
        [(_, Aload(0)), (_, Invokestatic(unregister)), (_, Return)]
            if call(
                unregister,
                "org/bukkit/event/HandlerList",
                "unregisterAll",
                "(Lorg/bukkit/plugin/Plugin;)V",
            ) =>
        {
            Ok(())
        }
        _ => Err(format!("{CLASS}.onDisable: desregistro fuera del perfil").into()),
    }
}

fn translate_event(class: &ClassFile<'_>, name: &str, event: &str, setter: &str) -> Result<bool> {
    let owner = format!("org/bukkit/event/player/{event}");
    let signature = format!("(L{owner};)V");
    let method = method(class, name, &signature)?;
    let annotations: Vec<_> = method
        .attributes
        .iter()
        .filter_map(|attribute| match &attribute.data {
            AttributeData::RuntimeVisibleAnnotations(annotations) => Some(annotations.as_slice()),
            _ => None,
        })
        .collect();
    match annotations.as_slice() {
        [[annotation]]
            if annotation.type_descriptor.to_string() == "Lorg/bukkit/event/EventHandler;" =>
        {
            match annotation.elements.as_slice() {
                [element] if element.name == "priority" => match &element.value {
                    AnnotationElementValue::EnumConstant {
                        type_name,
                        const_name,
                    } if type_name.to_string() == "Lorg/bukkit/event/EventPriority;"
                        && const_name == "HIGHEST" => {}
                    _ => {
                        return Err(
                            format!("{CLASS}.{name}: prioridad Bukkit fuera del perfil").into()
                        );
                    }
                },
                _ => {
                    return Err(format!("{CLASS}.{name}: anotación Bukkit fuera del perfil").into());
                }
            }
        }
        _ => return Err(format!("{CLASS}.{name}: falta @EventHandler").into()),
    }

    use Opcode::{AconstNull, Aload, Invokevirtual, Nop, Return};
    let body = code_body(method)?;
    let code = instructions(method, 0, 2)?;
    let invalid =
        |offset| format!("{CLASS}.{name}{signature}, bytecode @{offset}: cuerpo fuera del perfil");
    let (last_offset, last) = code.last().ok_or_else(|| invalid(0))?;
    if !matches!(last, Return) {
        return Err(invalid(*last_offset).into());
    }
    let mut code = code.iter().filter(|(_, opcode)| !matches!(opcode, Nop));
    let (first_offset, first) = code.next().ok_or_else(|| invalid(0))?;
    let suppress = match first {
        Return => false,
        Aload(1) if body.max_stack >= 2 => {
            match code.next() {
                Some((_, AconstNull)) => {}
                Some((offset, _)) => return Err(invalid(*offset).into()),
                None => return Err(invalid(*first_offset).into()),
            }
            match code.next() {
                Some((_, Invokevirtual(member)))
                    if call(member, &owner, setter, "(Ljava/lang/String;)V") => {}
                Some((offset, _)) => return Err(invalid(*offset).into()),
                None => return Err(invalid(*first_offset).into()),
            }
            match code.next() {
                Some((_, Return)) => true,
                Some((offset, _)) => return Err(invalid(*offset).into()),
                None => return Err(invalid(*first_offset).into()),
            }
        }
        _ => return Err(invalid(*first_offset).into()),
    };
    if let Some((offset, _)) = code.next() {
        return Err(invalid(*offset).into());
    }
    Ok(suppress)
}

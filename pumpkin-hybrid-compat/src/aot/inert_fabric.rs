use super::bytecode::{code_body, read_entry};
use crate::Result;
use cafebabe::{
    ClassAccessFlags, ClassFile, MethodAccessFlags, MethodInfo, ParseOptions, bytecode::Opcode,
};
use serde_json::Value;
use std::io::{Read, Seek};
use zip::ZipArchive;

const INITIALIZER: &str = "net/fabricmc/api/ModInitializer";
const EMPTY_SIGNATURE: &str = "()V";

pub(crate) fn verify_resource_wrapper(
    jar: &mut ZipArchive<impl Read + Seek>,
    path: &str,
) -> Result<bool> {
    // Modrinth's multi-loader datapack packaging adds a Forge discovery class.
    let Some(package) = path
        .strip_prefix("com/modrinth/")
        .and_then(|path| path.strip_suffix("/ModrinthWrapper.class"))
    else {
        return Ok(false);
    };
    if package.is_empty()
        || !package
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    {
        return Ok(false);
    }
    let bytes = read_entry(jar, path, 16 * 1024)?;
    let class = cafebabe::parse_class_with_options(&bytes, &ParseOptions::default())
        .map_err(|error| format!("{path}: {error}"))?;
    Ok(path.strip_suffix(".class") == Some(&*class.this_class)
        && class.minor_version == 0
        && (52..=69).contains(&class.major_version)
        && class.super_class.as_deref() == Some("java/lang/Object")
        && class.access_flags.contains(ClassAccessFlags::PUBLIC)
        && !class
            .access_flags
            .intersects(ClassAccessFlags::INTERFACE | ClassAccessFlags::ABSTRACT)
        && class.interfaces.is_empty()
        && class.fields.is_empty()
        && class.methods.len() == 1
        && matches!(
            method(&class, "<init>", false).and_then(is_empty_constructor),
            Ok(true)
        ))
}

pub(crate) fn verify(jar: &mut ZipArchive<impl Read + Seek>, metadata: &Value) -> Result<bool> {
    let mut remaining = 32;
    let has_initializer = match metadata.get("entrypoints") {
        None => false,
        Some(Value::Object(entrypoints)) if entrypoints.is_empty() => false,
        Some(Value::Object(entrypoints)) if entrypoints.len() == 1 => {
            let main = entrypoints
                .get("main")
                .and_then(Value::as_array)
                .ok_or("se requiere una lista de inicializadores main")?;
            for initializer in main {
                let name = initializer
                    .as_str()
                    .ok_or("se requiere una clase inicializadora sin adaptador")?
                    .replace('.', "/");
                verify_method(jar, &name, "onInitialize", true, &mut remaining)?;
            }
            !main.is_empty()
        }
        _ => return Err("entrypoints fuera del contrato de inicialización vacía".into()),
    };
    if let Some(mixins) = metadata.get("mixins") {
        let configs = mixins.as_array().ok_or("se requiere una lista de mixins")?;
        if configs.len() > 32 {
            return Err("demasiadas configuraciones Mixin".into());
        }
        for config in configs {
            let name = config
                .as_str()
                .ok_or("se requiere una ruta de configuración Mixin")?;
            let data = read_entry(jar, name, 64 * 1024)?;
            let config: serde_json::Map<String, Value> =
                serde_json::from_slice(&data).map_err(|error| format!("{name}: {error}"))?;
            for (key, value) in config {
                match key.as_str() {
                    "mixins" | "server" | "client"
                        if value.as_array().is_some_and(Vec::is_empty) => {}
                    "required" if value.is_boolean() => {}
                    "minVersion" | "package" | "compatibilityLevel" | "refmap"
                        if value.is_string() => {}
                    "injectors"
                        if value.as_object().is_some_and(|options| {
                            options
                                .iter()
                                .all(|(key, value)| key == "defaultRequire" && value.is_i64())
                        }) => {}
                    _ => {
                        return Err(
                            format!("{name}: {key} fuera del contrato de Mixin vacío").into()
                        );
                    }
                }
            }
        }
    }
    Ok(has_initializer)
}

fn verify_method(
    jar: &mut ZipArchive<impl Read + Seek>,
    name: &str,
    target: &str,
    initializer: bool,
    remaining: &mut u8,
) -> Result<()> {
    let context = || format!("{name}.{target}{EMPTY_SIGNATURE}");
    *remaining = remaining.checked_sub(1).ok_or_else(|| {
        format!(
            "{}: demasiadas llamadas en el inicializador Fabric",
            context()
        )
    })?;
    if name.split('/').any(|segment| {
        segment.is_empty()
            || !segment
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$'))
    }) {
        return Err(format!("{}: nombre de clase inválido", context()).into());
    }
    let bytes = read_entry(jar, &format!("{name}.class"), 256 * 1024)
        .map_err(|error| format!("{}: {error}", context()))?;
    let class = cafebabe::parse_class_with_options(&bytes, &ParseOptions::default())
        .map_err(|error| format!("{}: {error}", context()))?;
    if &*class.this_class != name
        || class.minor_version != 0
        || !(52..=69).contains(&class.major_version)
        || class.super_class.as_deref() != Some("java/lang/Object")
        || !class.access_flags.contains(ClassAccessFlags::PUBLIC)
        || class
            .access_flags
            .intersects(ClassAccessFlags::INTERFACE | ClassAccessFlags::ABSTRACT)
        || class.methods.iter().any(|method| method.name == "<clinit>")
        || (initializer
            && !matches!(class.interfaces.as_slice(), [interface] if &**interface == INITIALIZER))
        || (!initializer && !class.interfaces.is_empty())
    {
        return Err(format!(
            "{}: estructura o inicialización de clase fuera del perfil",
            context()
        )
        .into());
    }
    if initializer && !is_empty_constructor(method(&class, "<init>", false)?)? {
        return Err(
            format!("{name}.<init>{EMPTY_SIGNATURE}: se requiere un constructor vacío").into(),
        );
    }
    let body = method(&class, target, !initializer)
        .and_then(instructions)
        .map_err(|error| format!("{}: {error}", context()))?;
    let Some(((last_offset, last), calls)) = body.split_last() else {
        return Err(format!("{}: se requiere return en el inicializador", context()).into());
    };
    if !matches!(last, Opcode::Return) {
        return Err(format!("{}: se requiere return en offset {last_offset}", context()).into());
    }
    for (offset, opcode) in calls {
        if let Opcode::Invokestatic(member) = opcode
            && member.name_and_type.descriptor == EMPTY_SIGNATURE
            && !member.name_and_type.name.starts_with('<')
        {
            verify_method(
                jar,
                &member.class_name,
                &member.name_and_type.name,
                false,
                remaining,
            )?;
        } else {
            return Err(format!("{}: bytecode con efectos en offset {offset}", context()).into());
        }
    }
    Ok(())
}

fn is_empty_constructor(method: &MethodInfo<'_>) -> Result<bool> {
    Ok(matches!(
        instructions(method)?,
        [(_, Opcode::Aload(0)), (_, Opcode::Invokespecial(member)), (_, Opcode::Return)]
            if member.class_name == "java/lang/Object"
                && member.name_and_type.name == "<init>"
                && member.name_and_type.descriptor == EMPTY_SIGNATURE
    ))
}

fn method<'a, 'bytes>(
    class: &'a ClassFile<'bytes>,
    name: &str,
    is_static: bool,
) -> Result<&'a MethodInfo<'bytes>> {
    let mut matches = class
        .methods
        .iter()
        .filter(|method| method.name == name && method.descriptor.to_string() == EMPTY_SIGNATURE);
    let method = matches.next().ok_or("método sin argumentos ausente")?;
    let flags = method.access_flags;
    if matches.next().is_some()
        || !flags.contains(MethodAccessFlags::PUBLIC)
        || flags.contains(MethodAccessFlags::STATIC) != is_static
        || flags.intersects(
            MethodAccessFlags::NATIVE
                | MethodAccessFlags::ABSTRACT
                | MethodAccessFlags::SYNCHRONIZED,
        )
    {
        return Err("método fuera del perfil de inicialización vacía".into());
    }
    Ok(method)
}

fn instructions<'a, 'bytes>(
    method: &'a MethodInfo<'bytes>,
) -> Result<&'a [(usize, Opcode<'bytes>)]> {
    Ok(&code_body(method)?
        .bytecode
        .as_ref()
        .ok_or("Faltan las instrucciones del método")?
        .opcodes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    #[test]
    fn accepts_empty_mixins_and_rejects_transformers_even_without_an_initializer() {
        let metadata = serde_json::json!({"mixins": ["fixture.mixins.json"]});
        for (config, rejection) in [
            (
                r#"{"mixins":[],"server":[],"injectors":{"defaultRequire":1}}"#,
                None,
            ),
            (r#"{"mixins":[],"server":["Startup"]}"#, Some("server")),
            (
                r#"{"mixins":[],"plugin":"fixture.Bootstrap"}"#,
                Some("plugin"),
            ),
            (
                r#"{"mixins":[],"injectors":{"injectionPoints":["fixture.Point"]}}"#,
                Some("injectors"),
            ),
        ] {
            let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
            zip.start_file(
                "fixture.mixins.json",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(config.as_bytes()).unwrap();
            let mut archive = ZipArchive::new(zip.finish().unwrap()).unwrap();
            let result = verify(&mut archive, &metadata);
            match rejection {
                Some(field) => {
                    let error = result.unwrap_err().to_string();
                    assert!(
                        error.contains(&format!("fixture.mixins.json: {field}")),
                        "{error}"
                    );
                }
                None => assert!(!result.unwrap()),
            }
        }
    }
}

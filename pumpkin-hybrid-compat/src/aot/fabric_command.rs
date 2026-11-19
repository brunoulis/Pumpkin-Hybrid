use super::{
    bytecode,
    flow::Instruction,
    integer::{IntProgram, int_literal},
    native, prepare_cached,
};
use crate::{Result, jar_reader::JarReader};
use cafebabe::{
    ClassAccessFlags, ClassFile, MethodAccessFlags,
    attributes::{AttributeData, CodeData},
    bytecode::Opcode,
    constant_pool::{
        BootstrapArgument, InvokeDynamic, LiteralConstant, Loadable, MemberRef, ObjectArrayType,
        ReferenceKind,
    },
};
use cranelift_codegen::{
    ir::{AbiParam, InstBuilder, MemFlagsData, UserFuncName, types},
    isa::TargetIsa,
};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_module::{DataDescription, Linkage, Module};
use serde_json::Value;
use std::{
    borrow::Cow,
    cell::OnceCell,
    io::{Read, Seek},
    path::{Path, PathBuf},
    sync::Arc,
};

const FABRIC_EVENT: &str = "net/fabricmc/fabric/api/event/Event";
const REGISTER: &str = "net/fabricmc/fabric/api/command/v2/CommandRegistrationCallback";
const REGISTER_SIGNATURE: &str = concat!(
    "(Lcom/mojang/brigadier/CommandDispatcher;Lnet/minecraft/commands/CommandBuildContext;",
    "Lnet/minecraft/commands/Commands$CommandSelection;)V"
);
const BRIGADIER_CONTEXT: &str = "com/mojang/brigadier/context/CommandContext";
const RUN_SIGNATURE: &str = "(Lcom/mojang/brigadier/context/CommandContext;)I";
const BUILDER: &str = "com/mojang/brigadier/builder/LiteralArgumentBuilder";
const ARGUMENT_BUILDER: &str = "com/mojang/brigadier/builder/RequiredArgumentBuilder";
const INTEGER: &str = "com/mojang/brigadier/arguments/IntegerArgumentType";
const SOURCE: &str = "net/minecraft/commands/CommandSourceStack";
const LAMBDA_SIGNATURE: &str = concat!(
    "(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;",
    "Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodHandle;Ljava/lang/invoke/MethodType;)",
    "Ljava/lang/invoke/CallSite;"
);
const SYMBOL: &str = "pumpkin_fabric_run_command";
type Callback = unsafe extern "C" fn(i32, *mut *const u8, *mut i32) -> i32;

pub struct IntegerArgument {
    pub name: String,
    pub min: i32,
    pub max: i32,
}

pub struct FabricCommand {
    pub id: String,
    pub version: String,
    pub command: String,
    pub argument: Option<IntegerArgument>,
}

struct Translation {
    identity: FabricCommand,
    body: CommandBody,
}

struct CommandBody {
    message: String,
    number: Option<(usize, usize)>,
    result: usize,
    program: IntProgram,
}

pub struct PreparedFabricCommand {
    pub identity: FabricCommand,
    pub module: PathBuf,
    pub cache_hit: bool,
    callback: Callback,
    message_len: usize,
    prefix_len: Option<usize>,
    _library: libloading::Library,
}

impl PreparedFabricCommand {
    pub fn run(&self, argument: Option<i32>) -> Result<(Cow<'_, str>, i32)> {
        let argument = match (self.identity.argument.as_ref(), argument) {
            (None, None) => 0,
            (Some(spec), Some(value)) if (spec.min..=spec.max).contains(&value) => value,
            _ => return Err("Argumento del comando Fabric fuera del contrato".into()),
        };
        let mut message = std::ptr::null();
        let mut number = 0;
        // SAFETY: the generated function writes the literal's address and optional integer.
        let result = unsafe { (self.callback)(argument, &mut message, &mut number) };
        if message.is_null() {
            return Err("El callback Fabric no devolvió el texto".into());
        }
        // SAFETY: the live library owns the literal with the verified length.
        let bytes = unsafe { std::slice::from_raw_parts(message, self.message_len) };
        let text = std::str::from_utf8(bytes)?;
        let message = match self.prefix_len {
            None => Cow::Borrowed(text),
            Some(split) => {
                let (prefix, suffix) = text
                    .split_at_checked(split)
                    .ok_or("Plantilla Fabric inválida")?;
                Cow::Owned(format!("{prefix}{number}{suffix}"))
            }
        };
        Ok((message, result))
    }
}

pub fn inspect_fabric_command(jar: &Path) -> Result<Option<FabricCommand>> {
    Ok(read(JarReader::open(jar)?)?.map(|command| command.identity))
}

pub fn prepare_fabric_command(jar: &Path, cache: &Path) -> Result<PreparedFabricCommand> {
    let verified = OnceCell::new();
    let ((library, callback), module, cache_hit) = prepare_cached(
        jar,
        cache,
        concat!(
            include_str!("fabric_command.rs"),
            include_str!("integer.rs")
        )
        .as_bytes(),
        |archive, _| {
            let command = read(archive)?.ok_or("Falta un comando Fabric admitido")?;
            verified
                .set(command)
                .map_err(|_| "El JAR Fabric ya se leyó")?;
            Ok(Vec::new())
        },
        |_, isa| emit(verified.get().expect("verified command"), isa),
        |path, _| {
            let library = native::load_library(path)?;
            // SAFETY: emit exports SYMBOL with Callback's signature.
            let callback = unsafe { *library.get::<Callback>(SYMBOL.as_bytes())? };
            Ok((library, callback))
        },
    )?;
    let translation = verified.into_inner().expect("verified command");
    Ok(PreparedFabricCommand {
        identity: translation.identity,
        module,
        cache_hit,
        callback,
        message_len: translation.body.message.len(),
        prefix_len: translation.body.number.map(|(_, prefix)| prefix),
        _library: library,
    })
}

fn read(file: impl Read + Seek) -> Result<Option<Translation>> {
    let mut archive = zip::ZipArchive::new(file)?;
    if archive.index_for_name("fabric.mod.json").is_none() {
        return Ok(None);
    }
    let metadata: Value = serde_json::from_slice(&bytecode::read_entry(
        &mut archive,
        "fabric.mod.json",
        128 * 1024,
    )?)?;
    let Some(points) = metadata["entrypoints"]
        .as_object()
        .filter(|entry| !entry.is_empty())
    else {
        return Ok(None);
    };
    if metadata["depends"].get("fabric-command-api-v2").is_none()
        && metadata["depends"].get("fabric-api").is_none()
    {
        return Ok(None);
    }
    for field in [
        "mixins",
        "jars",
        "languageAdapters",
        "accessWidener",
        "classTweaker",
    ] {
        if metadata.get(field).is_some_and(|value| {
            !value.as_array().is_some_and(Vec::is_empty)
                && !value.as_object().is_some_and(serde_json::Map::is_empty)
        }) {
            return Err(format!("fabric.mod.json: {field} fuera del contrato de comandos").into());
        }
    }
    if metadata["schemaVersion"] != 1
        || !matches!(
            metadata["environment"].as_str().unwrap_or("*"),
            "*" | "server"
        )
        || points.len() != 1
    {
        return Err("fabric.mod.json: se requiere un único punto de entrada de servidor".into());
    }
    let (interface, initializer, entries) = if let Some(main) = points.get("main") {
        ("net/fabricmc/api/ModInitializer", "onInitialize", main)
    } else if let Some(server) = points.get("server") {
        (
            "net/fabricmc/api/DedicatedServerModInitializer",
            "onInitializeServer",
            server,
        )
    } else {
        return Err("fabric.mod.json: se requiere entrypoints.main o entrypoints.server".into());
    };
    let Some([name]) = entries.as_array().map(Vec::as_slice) else {
        return Err("fabric.mod.json: se requiere exactamente una clase de entrada".into());
    };
    let name = name
        .as_str()
        .ok_or("fabric.mod.json: entrypoint sin nombre de clase")?;
    if !name.split('.').all(|segment| {
        !segment.is_empty()
            && segment
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$'))
    }) {
        return Err(format!("fabric.mod.json: clase de entrada inválida {name:?}").into());
    }
    let name = name.replace('.', "/");
    let entry = format!("{name}.class");
    if let Some(other) = archive.file_names().find(|path| {
        !path.ends_with('/')
            && ((path.ends_with(".class") && *path != entry)
                || path.ends_with(".jar")
                || path.starts_with("data/"))
    }) {
        return Err(format!("{other}: recurso fuera del contrato de comandos Fabric").into());
    }
    let id = metadata["id"]
        .as_str()
        .filter(|id| {
            (2..=64).contains(&id.len())
                && id.as_bytes()[0].is_ascii_lowercase()
                && id.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
        })
        .ok_or("fabric.mod.json: id Fabric inválido")?
        .to_owned();
    let version = metadata["version"]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or("fabric.mod.json: falta version")?
        .to_owned();
    let bytes = bytecode::read_entry(&mut archive, &entry, 64 * 1024)?;
    let class = cafebabe::parse_class(&bytes)?;
    if *class.this_class != name
        || class.super_class.as_deref() != Some("java/lang/Object")
        || !matches!(class.interfaces.as_slice(), [only] if &**only == interface)
        || !class.fields.is_empty()
        || class.methods.len() != 4
        || !class.access_flags.contains(ClassAccessFlags::PUBLIC)
        || class
            .access_flags
            .intersects(ClassAccessFlags::ABSTRACT | ClassAccessFlags::INTERFACE)
        || !(61..=69).contains(&class.major_version)
        || class.minor_version != 0
    {
        return Err(format!("{name}: clase de entrada fuera del contrato de comandos").into());
    }
    let code = opcodes(method(&class, "<init>", "()V", false, 1, 1)?);
    if !matches!(code, [(_, Opcode::Aload(0)), (_, Opcode::Invokespecial(member)), (_, Opcode::Return)]
        if call(member, "java/lang/Object", "<init>", "()V"))
    {
        return Err(format!("{name}.<init>: constructor fuera del contrato").into());
    }
    let register = registration(&class, initializer)?;
    let (command, argument, execute) = command_declaration(&class, register)?;
    let body = command_body(&class, execute, argument.as_ref())?;
    Ok(Some(Translation {
        identity: FabricCommand {
            id,
            version,
            command: command.to_owned(),
            argument,
        },
        body,
    }))
}

fn registration<'a>(class: &'a ClassFile<'_>, initializer: &str) -> Result<&'a str> {
    let code = opcodes(method(class, initializer, "()V", false, 2, 1)?);
    if let [
        (_, Opcode::Getstatic(event)),
        (_, Opcode::Invokedynamic(listener)),
        (_, Opcode::Invokevirtual(register)),
        (_, Opcode::Return),
    ] = code
        && call(
            event,
            REGISTER,
            "EVENT",
            "Lnet/fabricmc/fabric/api/event/Event;",
        )
        && call(register, FABRIC_EVENT, "register", "(Ljava/lang/Object;)V")
        && let Some(target) = lambda(
            class,
            listener,
            "register",
            "()Lnet/fabricmc/fabric/api/command/v2/CommandRegistrationCallback;",
            REGISTER_SIGNATURE,
        )
    {
        return Ok(target);
    }
    Err(format!(
        "{}.{initializer}: se esperaba CommandRegistrationCallback.EVENT.register",
        class.this_class
    )
    .into())
}

fn command_declaration<'a>(
    class: &'a ClassFile<'_>,
    name: &str,
) -> Result<(&'a str, Option<IntegerArgument>, &'a str)> {
    let body = method(class, name, REGISTER_SIGNATURE, true, 3, 3)?;
    let invalid = || {
        format!(
            "{}.{name}: se esperaba un comando literal con un callback sin captura",
            class.this_class
        )
    };
    let [
        (_, Opcode::Aload(0)),
        (_, literal),
        (_, Opcode::Invokestatic(builder)),
        branch @ ..,
        (_, Opcode::Checkcast(ObjectArrayType::BinaryName(cast))),
        (_, Opcode::Invokevirtual(register)),
        (_, Opcode::Pop),
        (_, Opcode::Return),
    ] = opcodes(body)
    else {
        return Err(invalid().into());
    };
    if !call(
        builder,
        "net/minecraft/commands/Commands",
        "literal",
        "(Ljava/lang/String;)Lcom/mojang/brigadier/builder/LiteralArgumentBuilder;",
    ) || cast != BUILDER
        || !call(
            register,
            "com/mojang/brigadier/CommandDispatcher",
            "register",
            "(Lcom/mojang/brigadier/builder/LiteralArgumentBuilder;)Lcom/mojang/brigadier/tree/LiteralCommandNode;",
        )
    {
        return Err(invalid().into());
    }
    let command = string(literal)
        .filter(|name| valid_identifier(name, false))
        .ok_or_else(invalid)?;
    let (argument, listener, executes, owner) = match branch {
        [
            (_, Opcode::Invokedynamic(listener)),
            (_, Opcode::Invokevirtual(executes)),
        ] => (None, listener, executes, BUILDER),
        [
            (_, literal),
            bounds @ ..,
            (_, Opcode::Invokestatic(integer)),
            (_, Opcode::Invokestatic(argument)),
            (_, Opcode::Invokedynamic(listener)),
            (_, Opcode::Invokevirtual(executes)),
            (_, Opcode::Invokevirtual(then)),
        ] if call(
            argument,
            "net/minecraft/commands/Commands",
            "argument",
            "(Ljava/lang/String;Lcom/mojang/brigadier/arguments/ArgumentType;)Lcom/mojang/brigadier/builder/RequiredArgumentBuilder;",
        ) && call(
            then,
            BUILDER,
            "then",
            "(Lcom/mojang/brigadier/builder/ArgumentBuilder;)Lcom/mojang/brigadier/builder/ArgumentBuilder;",
        ) =>
        {
            let name = string(literal)
                .filter(|name| valid_identifier(name, true))
                .ok_or_else(invalid)?;
            let (min, max, descriptor) = match bounds {
                [] => (
                    i32::MIN,
                    i32::MAX,
                    "()Lcom/mojang/brigadier/arguments/IntegerArgumentType;",
                ),
                [(_, min)] => (
                    int_literal(min).ok_or_else(invalid)?,
                    i32::MAX,
                    "(I)Lcom/mojang/brigadier/arguments/IntegerArgumentType;",
                ),
                [(_, min), (_, max)] => (
                    int_literal(min).ok_or_else(invalid)?,
                    int_literal(max).ok_or_else(invalid)?,
                    "(II)Lcom/mojang/brigadier/arguments/IntegerArgumentType;",
                ),
                _ => return Err(invalid().into()),
            };
            if min > max
                || usize::from(body.max_stack) < (bounds.len() + 3).max(4)
                || !call(integer, INTEGER, "integer", descriptor)
            {
                return Err(invalid().into());
            }
            (
                Some(IntegerArgument {
                    name: name.to_owned(),
                    min,
                    max,
                }),
                listener,
                executes,
                ARGUMENT_BUILDER,
            )
        }
        _ => return Err(invalid().into()),
    };
    if !call(
        executes,
        owner,
        "executes",
        "(Lcom/mojang/brigadier/Command;)Lcom/mojang/brigadier/builder/ArgumentBuilder;",
    ) {
        return Err(invalid().into());
    }
    let target = lambda(
        class,
        listener,
        "run",
        "()Lcom/mojang/brigadier/Command;",
        RUN_SIGNATURE,
    )
    .ok_or_else(invalid)?;
    Ok((command, argument, target))
}

fn valid_identifier(name: &str, upper: bool) -> bool {
    (1..=64).contains(&name.len())
        && name.bytes().all(|byte| {
            byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || matches!(byte, b'_' | b'-')
                || upper && byte.is_ascii_uppercase()
        })
}

fn command_body(
    class: &ClassFile<'_>,
    name: &str,
    argument: Option<&IntegerArgument>,
) -> Result<CommandBody> {
    let parsed = method(class, name, RUN_SIGNATURE, true, 2, 1)?;
    let code = opcodes(parsed);
    let invalid = || {
        format!(
            "{}.{name}: se esperaba un mensaje literal al emisor y un retorno entero",
            class.this_class
        )
    };
    let beginning = code.windows(3).position(|window| {
        matches!(window, [(_, Opcode::Aload(0)), (_, Opcode::Invokevirtual(source)),
            (_, Opcode::Checkcast(ObjectArrayType::BinaryName(cast)))]
            if cast == SOURCE && call(source, BRIGADIER_CONTEXT, "getSource", "()Ljava/lang/Object;"))
    }).ok_or_else(invalid)?;
    let rest = &code[beginning + 3..];
    let finish = rest.windows(2).position(|window| {
        matches!(window, [(_, Opcode::Invokestatic(component)), (_, Opcode::Invokevirtual(send))]
            if call(component, "net/minecraft/network/chat/Component", "literal",
                "(Ljava/lang/String;)Lnet/minecraft/network/chat/MutableComponent;")
                && call(send, SOURCE, "sendSystemMessage", "(Lnet/minecraft/network/chat/Component;)V"))
    }).ok_or_else(invalid)?;
    let read_argument = |instructions: &[Instruction<'_>]| {
        matches!(instructions, [
            (_, Opcode::Aload(0)), (_, literal), (_, Opcode::Invokestatic(get)), ..
        ] if argument.is_some_and(|argument| string(literal) == Some(argument.name.as_str()))
            && call(get, INTEGER, "getInteger", "(Lcom/mojang/brigadier/context/CommandContext;Ljava/lang/String;)I"))
    };
    let mut program = IntProgram::new(parsed.max_locals);
    let translate_error = |error| format!("{}.{name}: {error}", class.this_class);
    if !program
        .translate(&code[..beginning], parsed.max_stack, read_argument)
        .map_err(translate_error)?
        .is_empty()
    {
        return Err(invalid().into());
    }
    let (message, number) = match &rest[..finish] {
        [(_, literal)] => (
            string(literal)
                .filter(|message| message.len() <= 4096)
                .ok_or_else(invalid)?
                .to_owned(),
            None,
        ),
        [expression @ .., (_, Opcode::Invokedynamic(site))] => {
            let (prefix, suffix) = decimal_template(class, site).ok_or_else(invalid)?;
            let values = program
                .translate(expression, parsed.max_stack - 1, read_argument)
                .map_err(translate_error)?;
            let [number] = values.as_slice() else {
                return Err(invalid().into());
            };
            (format!("{prefix}{suffix}"), Some((*number, prefix.len())))
        }
        _ => return Err(invalid().into()),
    };
    let [expression @ .., (_, Opcode::Ireturn)] = &rest[finish + 2..] else {
        return Err(invalid().into());
    };
    let values = program
        .translate(expression, parsed.max_stack, read_argument)
        .map_err(translate_error)?;
    let [result] = values.as_slice() else {
        return Err(invalid().into());
    };
    Ok(CommandBody {
        message,
        number,
        result: *result,
        program,
    })
}

fn decimal_template<'a>(
    class: &'a ClassFile<'_>,
    site: &InvokeDynamic<'_>,
) -> Option<(&'a str, &'a str)> {
    const NAME: &str = "makeConcatWithConstants";
    const DESCRIPTOR: &str = concat!(
        "(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;",
        "Ljava/lang/invoke/MethodType;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/invoke/CallSite;"
    );
    let bootstrap = bootstrap(class, site)?;
    let handle = &bootstrap.method;
    if site.name_and_type.name != NAME
        || site.name_and_type.descriptor != "(I)Ljava/lang/String;"
        || !matches!(handle.kind, ReferenceKind::InvokeStatic)
        || handle.class_name != "java/lang/invoke/StringConcatFactory"
        || handle.member_ref.name != NAME
        || handle.member_ref.descriptor != DESCRIPTOR
    {
        return None;
    }
    let [BootstrapArgument::LiteralConstant(LiteralConstant::String(recipe))] =
        bootstrap.arguments.as_slice()
    else {
        return None;
    };
    let (prefix, suffix) = recipe.split_once('\u{1}')?;
    (recipe.len() <= 4096 && !recipe.contains('\u{2}') && !suffix.contains('\u{1}'))
        .then_some((prefix, suffix))
}

fn method<'a, 'bytes>(
    class: &'a ClassFile<'bytes>,
    name: &str,
    descriptor: &str,
    static_method: bool,
    stack: u16,
    locals: u16,
) -> Result<&'a CodeData<'bytes>> {
    use MethodAccessFlags as Flags;
    let unsupported = || {
        format!(
            "{}.{name}{descriptor}: método fuera del contrato",
            class.this_class
        )
    };
    let visibility = if static_method {
        Flags::STATIC
    } else {
        Flags::PUBLIC
    };
    let mut entries = class
        .methods
        .iter()
        .filter(|method| method.name == name && method.descriptor.to_string() == descriptor);
    let method = entries
        .next()
        .filter(|method| {
            method.access_flags.contains(visibility)
                && method.access_flags.contains(Flags::STATIC) == static_method
                && !method
                    .access_flags
                    .intersects(Flags::SYNCHRONIZED | Flags::NATIVE | Flags::ABSTRACT)
        })
        .ok_or_else(unsupported)?;
    let body = bytecode::code_body(method)?;
    if entries.next().is_some() || body.max_stack < stack || body.max_locals < locals {
        return Err(unsupported().into());
    }
    body.bytecode.as_ref().ok_or_else(unsupported)?;
    Ok(body)
}

fn opcodes<'a, 'bytes>(body: &'a CodeData<'bytes>) -> &'a [Instruction<'bytes>] {
    &body.bytecode.as_ref().expect("verified method").opcodes
}

fn bootstrap<'a, 'bytes>(
    class: &'a ClassFile<'bytes>,
    site: &InvokeDynamic<'_>,
) -> Option<&'a cafebabe::attributes::BootstrapMethodEntry<'bytes>> {
    class
        .attributes
        .iter()
        .find_map(|attribute| match &attribute.data {
            AttributeData::BootstrapMethods(methods) => methods.get(usize::from(site.attr_index)),
            _ => None,
        })
}

fn call(member: &MemberRef<'_>, owner: &str, name: &str, descriptor: &str) -> bool {
    member.name_and_type.name == name && bytecode::matches_member(member, owner, descriptor)
}

fn lambda<'a>(
    class: &'a ClassFile<'_>,
    site: &InvokeDynamic<'_>,
    name: &str,
    descriptor: &str,
    method: &str,
) -> Option<&'a str> {
    let bootstrap = bootstrap(class, site)?;
    let [
        BootstrapArgument::MethodType(sam),
        BootstrapArgument::MethodHandle(target),
        BootstrapArgument::MethodType(instance),
    ] = bootstrap.arguments.as_slice()
    else {
        return None;
    };
    let handle = &bootstrap.method;
    (site.name_and_type.name == name
        && site.name_and_type.descriptor == descriptor
        && handle.class_name == "java/lang/invoke/LambdaMetafactory"
        && handle.member_ref.name == "metafactory"
        && handle.member_ref.descriptor == LAMBDA_SIGNATURE
        && matches!(handle.kind, ReferenceKind::InvokeStatic)
        && matches!(target.kind, ReferenceKind::InvokeStatic)
        && *target.class_name == *class.this_class
        && target.member_ref.descriptor == method
        && sam == method
        && instance == method)
        .then_some(&target.member_ref.name)
}

fn string<'a>(opcode: &'a Opcode<'_>) -> Option<&'a str> {
    match opcode {
        Opcode::Ldc(Loadable::LiteralConstant(LiteralConstant::String(text)))
        | Opcode::LdcW(Loadable::LiteralConstant(LiteralConstant::String(text))) => Some(text),
        _ => None,
    }
}

fn emit(command: &Translation, isa: Arc<dyn TargetIsa>) -> Result<Vec<u8>> {
    let mut object = native::new_module(isa)?;
    let data = object.declare_data("command_text", Linkage::Local, false, false)?;
    let mut description = DataDescription::new();
    let mut message = command.body.message.as_bytes().to_vec();
    message.push(0);
    description.define(message.into_boxed_slice());
    object.define_data(data, &description)?;
    let config = object.target_config();
    let pointer = config.pointer_type();
    let mut context = object.make_context();
    context
        .func
        .signature
        .params
        .extend([types::I32, pointer, pointer].map(AbiParam::new));
    context
        .func
        .signature
        .returns
        .push(AbiParam::new(types::I32));
    let function = object.declare_function(SYMBOL, Linkage::Export, &context.func.signature)?;
    context.func.name = UserFuncName::user(0, function.as_u32());
    let mut front = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut context.func, &mut front);
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    builder.seal_block(entry);
    let [argument, output, number]: [_; 3] = builder.block_params(entry).try_into()?;
    let address = object.declare_data_in_func(data, builder.func);
    let text = builder.ins().symbol_value(pointer, address);
    builder.ins().store(MemFlagsData::new(), text, output, 0);
    let values = command.body.program.emit(&mut builder, argument);
    if let Some((id, _)) = command.body.number {
        builder
            .ins()
            .store(MemFlagsData::new(), values[id], number, 0);
    }
    let result = values[command.body.result];
    builder.ins().return_(&[result]);
    builder.finalize(config);
    object.define_function(function, &mut context)?;
    Ok(object.finish().emit()?)
}

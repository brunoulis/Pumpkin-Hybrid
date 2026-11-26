use super::{
    bytecode,
    flow::Instruction,
    integer::{IntProgram, int_literal},
    native, prepare_cached,
};
use crate::{
    Result,
    jar_reader::{JarReader, read_fabric_metadata},
};
use cafebabe::{
    ClassAccessFlags, ClassFile, FieldAccessFlags, MethodAccessFlags,
    attributes::{AttributeData, CodeData},
    bytecode::{ByteCode, Opcode},
    constant_pool::{
        BootstrapArgument, InvokeDynamic, LiteralConstant, Loadable, MemberRef, ObjectArrayType,
        ReferenceKind,
    },
};
use cranelift_codegen::{
    ir::{
        AbiParam, InstBuilder, MemFlagsData, UserFuncName, Value as IrValue, condcodes::IntCC,
        types,
    },
    isa::TargetIsa,
};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_module::{DataDescription, Linkage, Module};
use cranelift_object::ObjectModule;
use serde_json::Value;
use std::{
    borrow::Cow,
    cell::OnceCell,
    collections::BTreeSet,
    io::{Read, Seek},
    path::{Path, PathBuf},
    sync::Arc,
};

mod flight;
mod permission;
mod statistic;
mod text_argument;
mod world;
use flight::{FlightBody, FlightLayout};
pub use flight::{FlightEffect, FlightTarget};
pub use permission::CommandPermission;
pub use statistic::FabricStatistic;
use statistic::{StatisticBody, StatisticLayout};
use world::{PositionExpression, WorldCommand};

const FABRIC_EVENT: &str = "net/fabricmc/fabric/api/event/Event";
const REGISTER: &str = "net/fabricmc/fabric/api/command/v2/CommandRegistrationCallback";
const REGISTER_SIGNATURE: &str = concat!(
    "(Lcom/mojang/brigadier/CommandDispatcher;Lnet/minecraft/commands/CommandBuildContext;",
    "Lnet/minecraft/commands/Commands$CommandSelection;)V"
);
const DISPATCHER_SIGNATURE: &str = "(Lcom/mojang/brigadier/CommandDispatcher;)V";
const BRIGADIER_CONTEXT: &str = "com/mojang/brigadier/context/CommandContext";
const RUN_SIGNATURE: &str = "(Lcom/mojang/brigadier/context/CommandContext;)I";
const BUILDER: &str = "com/mojang/brigadier/builder/LiteralArgumentBuilder";
const ARGUMENT_BUILDER: &str = "com/mojang/brigadier/builder/RequiredArgumentBuilder";
const BASE_BUILDER: &str = "com/mojang/brigadier/builder/ArgumentBuilder";
const LITERAL_SIGNATURE: &str =
    "(Ljava/lang/String;)Lcom/mojang/brigadier/builder/LiteralArgumentBuilder;";
const INTEGER: &str = "com/mojang/brigadier/arguments/IntegerArgumentType";
const SOURCE: &str = "net/minecraft/commands/CommandSourceStack";
const COMMANDS: &str = "net/minecraft/commands/Commands";
const LAMBDA_SIGNATURE: &str = concat!(
    "(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;",
    "Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodHandle;Ljava/lang/invoke/MethodType;)",
    "Ljava/lang/invoke/CallSite;"
);
const START: i32 = 0;
const MATCHED: i32 = 1;
const UNMATCHED: i32 = 2;
type Callback = unsafe extern "C" fn(*const i32, i32, *mut *const u8, *mut [i64; 3]) -> i32;
pub const MAX_INTEGER_ARGUMENTS: usize = 16;

#[derive(Clone, PartialEq, Eq)]
pub struct IntegerArgument {
    pub name: String,
    pub min: i32,
    pub max: i32,
}

#[derive(Clone, PartialEq, Eq)]
pub enum CommandNode {
    Literal(String),
    Integer(IntegerArgument),
    Text { name: String, suggest_players: bool },
}

impl CommandNode {
    pub fn name(&self) -> &str {
        match self {
            Self::Literal(name) | Self::Text { name, .. } => name,
            Self::Integer(argument) => &argument.name,
        }
    }

    fn owner(&self) -> &'static str {
        match self {
            Self::Literal(_) => BUILDER,
            Self::Integer(_) | Self::Text { .. } => ARGUMENT_BUILDER,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct CommandStep {
    pub node: CommandNode,
    pub permission: Option<CommandPermission>,
}

pub struct FabricCommand {
    pub id: String,
    pub version: String,
    pub command: String,
    /// Nodes below the command root leading to this callback.
    pub path: Vec<CommandStep>,
    pub arguments: Vec<IntegerArgument>,
    pub permission: CommandPermission,
    pub block: Option<String>,
    pub expected_block: Option<String>,
    pub statistic: Option<FabricStatistic>,
    pub flight: Option<FlightTarget>,
}

struct Translation {
    identity: FabricCommand,
    body: Body,
}

enum Body {
    Message(CommandBody),
    Statistic(StatisticBody),
    Flight(FlightBody),
    SetBlock(PositionExpression),
    CheckBlock {
        position: PositionExpression,
        matched: CommandBody,
        unmatched: CommandBody,
    },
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
    output: Output,
    _library: Arc<libloading::Library>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum FabricEffect<'a> {
    Message { message: Cow<'a, str>, result: i32 },
    SetBlock([i32; 3]),
    CheckBlock([i32; 3]),
}

struct MessageLayout {
    len: usize,
    prefix_len: Option<usize>,
}

impl From<&CommandBody> for MessageLayout {
    fn from(body: &CommandBody) -> Self {
        Self {
            len: body.message.len(),
            prefix_len: body.number.map(|(_, prefix)| prefix),
        }
    }
}

enum Output {
    Message(MessageLayout),
    Statistic(StatisticLayout),
    Flight(FlightLayout),
    SetBlock,
    CheckBlock {
        matched: MessageLayout,
        unmatched: MessageLayout,
    },
}

struct CallbackResult {
    text: *const u8,
    values: [i64; 3],
    result: i32,
}

impl PreparedFabricCommand {
    pub fn run(&self, arguments: &[i32]) -> Result<FabricEffect<'_>> {
        if self.identity.statistic.is_some() {
            return Err("El comando Fabric requiere una estadística del jugador".into());
        }
        if self.identity.flight.is_some() {
            return Err("El comando Fabric requiere las capacidades del jugador".into());
        }
        let output = self.invoke(arguments, START, None)?;
        match &self.output {
            Output::Message(layout) => self.message(layout, output),
            Output::SetBlock => Ok(FabricEffect::SetBlock(
                output.values.map(|value| value as i32),
            )),
            Output::CheckBlock { .. } => Ok(FabricEffect::CheckBlock(
                output.values.map(|value| value as i32),
            )),
            Output::Statistic(_) => Err("Falta la estadística del jugador".into()),
            Output::Flight(_) => Err("Faltan las capacidades del jugador".into()),
        }
    }

    pub fn run_statistic(&self, value: i32) -> Result<FabricEffect<'_>> {
        let Output::Statistic(layout) = &self.output else {
            return Err("El comando Fabric no consulta estadísticas".into());
        };
        let output = self.invoke(&[], START, Some(value))?;
        let text = self.text(layout.len, output.text)?;
        Ok(FabricEffect::Message {
            message: Cow::Owned(layout.format(text, output.values)?),
            result: output.result,
        })
    }

    pub fn broadcasts_statistic_feedback(&self) -> bool {
        matches!(&self.output, Output::Statistic(layout) if layout.broadcast)
    }

    pub fn run_flight(&self, target: Option<(&str, bool)>) -> Result<FlightEffect<'_>> {
        let Output::Flight(layout) = &self.output else {
            return Err("El comando Fabric no modifica el vuelo".into());
        };
        match target {
            Some((name, current)) => {
                let output = self.invoke(&[], START, Some(i32::from(current)))?;
                let allow_flying = output.values[0] != 0;
                let label = self.text(layout.label_len(allow_flying), output.text)?;
                Ok(layout.change(name, label, allow_flying, output.result))
            }
            None => {
                let len = layout.missing_len()?;
                let output = self.invoke(&[], START, Some(-1))?;
                Ok(FlightEffect::Missing {
                    message: self.text(len, output.text)?,
                    result: output.result,
                })
            }
        }
    }

    pub fn finish_block_check(&self, arguments: &[i32], matches: bool) -> Result<FabricEffect<'_>> {
        let Output::CheckBlock { matched, unmatched } = &self.output else {
            return Err("El comando Fabric no consulta bloques".into());
        };
        let (phase, layout) = if matches {
            (MATCHED, matched)
        } else {
            (UNMATCHED, unmatched)
        };
        self.message(layout, self.invoke(arguments, phase, None)?)
    }

    fn invoke(&self, arguments: &[i32], phase: i32, scalar: Option<i32>) -> Result<CallbackResult> {
        let specs = &self.identity.arguments;
        if arguments.len() != specs.len()
            || arguments.len() > MAX_INTEGER_ARGUMENTS
            || !specs
                .iter()
                .zip(arguments)
                .all(|(spec, value)| (spec.min..=spec.max).contains(value))
        {
            return Err("Argumentos del comando Fabric fuera del contrato".into());
        }
        let mut input = [0; MAX_INTEGER_ARGUMENTS];
        input[..arguments.len()].copy_from_slice(arguments);
        if let Some(value) = scalar {
            input[0] = value;
        }
        let mut text = std::ptr::null();
        let mut values = [0; 3];
        // SAFETY: verified code indexes the fixed input array and writes up to three longs and a pointer.
        let result = unsafe { (self.callback)(input.as_ptr(), phase, &mut text, &mut values) };
        Ok(CallbackResult {
            text,
            values,
            result,
        })
    }

    fn text(&self, len: usize, text: *const u8) -> Result<&str> {
        if text.is_null() {
            return Err("El callback Fabric no devolvió el texto".into());
        }
        // SAFETY: the live library owns the literal with the verified length.
        let bytes = unsafe { std::slice::from_raw_parts(text, len) };
        Ok(std::str::from_utf8(bytes)?)
    }

    fn message(&self, layout: &MessageLayout, output: CallbackResult) -> Result<FabricEffect<'_>> {
        let text = self.text(layout.len, output.text)?;
        let message = match layout.prefix_len {
            None => Cow::Borrowed(text),
            Some(split) => {
                let (prefix, suffix) = text
                    .split_at_checked(split)
                    .ok_or("Plantilla Fabric inválida")?;
                Cow::Owned(format!("{prefix}{}{suffix}", output.values[0]))
            }
        };
        Ok(FabricEffect::Message {
            message,
            result: output.result,
        })
    }
}

pub fn inspect_fabric_command(jar: &Path) -> Result<Option<FabricCommand>> {
    inspect_fabric_commands(jar)?
        .map(single_command)
        .transpose()
}

/// Returns executable nodes in tree order, with each command root's paths contiguous.
pub fn inspect_fabric_commands(jar: &Path) -> Result<Option<Vec<FabricCommand>>> {
    Ok(read(JarReader::open(jar)?)?.map(|commands| {
        commands
            .into_iter()
            .map(|command| command.identity)
            .collect()
    }))
}

pub fn prepare_fabric_command(jar: &Path, cache: &Path) -> Result<PreparedFabricCommand> {
    single_command(prepare_commands(jar, cache, true)?)
}

/// Compiles one module for all executable nodes in the order used by `inspect_fabric_commands`.
pub fn prepare_fabric_commands(jar: &Path, cache: &Path) -> Result<Vec<PreparedFabricCommand>> {
    prepare_commands(jar, cache, false)
}

fn single_command<T>(mut commands: Vec<T>) -> Result<T> {
    if commands.len() != 1 {
        return Err("El JAR Fabric registra varios callbacks de comandos".into());
    }
    Ok(commands.pop().expect("one command"))
}

fn command_symbol(index: usize) -> String {
    format!("pumpkin_fabric_run_command_{index}")
}

fn prepare_commands(jar: &Path, cache: &Path, single: bool) -> Result<Vec<PreparedFabricCommand>> {
    let verified = OnceCell::new();
    let ((library, callbacks), module, cache_hit) = prepare_cached(
        jar,
        cache,
        concat!(
            include_str!("fabric_command.rs"),
            include_str!("fabric_command/flight.rs"),
            include_str!("fabric_command/permission.rs"),
            include_str!("fabric_command/text_argument.rs"),
            include_str!("fabric_command/world.rs"),
            include_str!("fabric_command/statistic.rs"),
            include_str!("integer.rs")
        )
        .as_bytes(),
        |archive, _| {
            let commands = read(archive)?.ok_or("Falta un comando Fabric admitido")?;
            if single && commands.len() != 1 {
                return Err("El JAR Fabric registra varios callbacks de comandos".into());
            }
            verified
                .set(commands)
                .map_err(|_| "El JAR Fabric ya se leyó")?;
            Ok(Vec::new())
        },
        |_, isa| emit(verified.get().expect("verified commands"), isa),
        |path, _| {
            let library = native::load_library(path)?;
            let callbacks = (0..verified.get().expect("verified commands").len())
                .map(|index| {
                    // SAFETY: emit exports each verified command with Callback's signature.
                    unsafe { library.get::<Callback>(command_symbol(index).as_bytes()) }
                        .map(|callback| *callback)
                })
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok((Arc::new(library), callbacks))
        },
    )?;
    Ok(verified
        .into_inner()
        .expect("verified commands")
        .into_iter()
        .zip(callbacks)
        .map(|(translation, callback)| {
            let output = match &translation.body {
                Body::Message(body) => Output::Message(body.into()),
                Body::Statistic(body) => Output::Statistic(body.layout()),
                Body::Flight(body) => Output::Flight(body.layout()),
                Body::SetBlock(_) => Output::SetBlock,
                Body::CheckBlock {
                    matched, unmatched, ..
                } => Output::CheckBlock {
                    matched: matched.into(),
                    unmatched: unmatched.into(),
                },
            };
            PreparedFabricCommand {
                identity: translation.identity,
                module: module.clone(),
                cache_hit,
                callback,
                output,
                _library: library.clone(),
            }
        })
        .collect())
}

fn read(file: impl Read + Seek) -> Result<Option<Vec<Translation>>> {
    let mut archive = zip::ZipArchive::new(file)?;
    if archive.index_for_name("fabric.mod.json").is_none() {
        return Ok(None);
    }
    let metadata: Value = read_fabric_metadata(&mut archive)?;
    let commands = read_entrypoints(&mut archive, &metadata)?;
    if commands.is_some()
        && archive.file_names().any(|path| {
            !path.ends_with('/')
                && (path.starts_with("data/")
                    || path
                        .split_once('/')
                        .is_some_and(|(_, tail)| tail.starts_with("data/")))
        })
        && crate::worldgen::read_fabric_worldgen(&mut archive, true)?.is_none()
    {
        return Err("El JAR de comandos contiene recursos de generación fuera del perfil".into());
    }
    Ok(commands)
}

pub(crate) fn inspect_entrypoints(
    archive: &mut zip::ZipArchive<impl Read + Seek>,
    metadata: &Value,
) -> Result<Option<Vec<FabricCommand>>> {
    Ok(read_entrypoints(archive, metadata)?.map(|commands| {
        commands
            .into_iter()
            .map(|command| command.identity)
            .collect()
    }))
}

fn read_entrypoints(
    archive: &mut zip::ZipArchive<impl Read + Seek>,
    metadata: &Value,
) -> Result<Option<Vec<Translation>>> {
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
    for field in ["jars", "languageAdapters"] {
        if metadata.get(field).is_some_and(|value| {
            !value.as_array().is_some_and(Vec::is_empty)
                && !value.as_object().is_some_and(serde_json::Map::is_empty)
        }) {
            return Err(format!("fabric.mod.json: {field} fuera del contrato de comandos").into());
        }
    }
    crate::aot::inert_fabric::verify_access_widener(archive, metadata)?;
    if let Some(mixins) = metadata.get("mixins") {
        for mixin in mixins
            .as_array()
            .ok_or("fabric.mod.json: mixins debe ser una lista")?
        {
            if !mixin.as_object().is_some_and(|entry| entry.len() == 2)
                || mixin["environment"] != "client"
                || !mixin["config"]
                    .as_str()
                    .is_some_and(|path| !path.is_empty())
            {
                return Err(format!(
                    "fabric.mod.json: mixin {} fuera del contrato de comandos",
                    mixin["config"]
                        .as_str()
                        .or(mixin.as_str())
                        .unwrap_or("<inválido>")
                )
                .into());
            }
        }
    }
    if metadata["schemaVersion"] != 1
        || !metadata
            .get("environment")
            .is_none_or(|side| matches!(side.as_str(), Some("*" | "server")))
    {
        return Err("fabric.mod.json: se requiere un mod de servidor con schemaVersion 1".into());
    }
    for phase in points.keys() {
        if !matches!(phase.as_str(), "main" | "server")
            && !super::inert_fabric::server_ignores(phase)
        {
            return Err(format!(
                "fabric.mod.json: entrypoints.{phase} fuera del contrato de comandos"
            )
            .into());
        }
    }
    if let Some(other) = archive.file_names().find(|path| {
        !path.ends_with('/')
            && (path.ends_with(".jar")
                || path.starts_with("META-INF/versions/")
                || path.starts_with("META-INF/services/"))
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
    let mut compiler = RegistrationCompiler {
        archive,
        id: &id,
        version: &version,
        names: BTreeSet::new(),
        translated: Vec::new(),
        remaining: 64,
    };
    let mut entrypoints = BTreeSet::new();
    for (phase, interface, initializer) in [
        ("main", "net/fabricmc/api/ModInitializer", "onInitialize"),
        (
            "server",
            "net/fabricmc/api/DedicatedServerModInitializer",
            "onInitializeServer",
        ),
    ] {
        let Some(entries) = points.get(phase) else {
            continue;
        };
        let entries = entries
            .as_array()
            .ok_or_else(|| format!("fabric.mod.json: entrypoints.{phase} debe ser una lista"))?;
        for entry in entries {
            let binary_name = entry.as_str().filter(|name| valid_class_name(name, '.'))
                .ok_or_else(|| format!("fabric.mod.json: entrypoints.{phase} requiere un nombre de clase sin adaptador"))?;
            if entrypoints.len() >= 32 || !entrypoints.insert(binary_name) {
                return Err(format!("fabric.mod.json: entrypoint {binary_name} duplicado o límite de 32 clases excedido").into());
            }
            let name = binary_name.replace('.', "/");
            let bytes = compiler.class_bytes(&name)?;
            let class =
                cafebabe::parse_class(&bytes).map_err(|error| format!("{name}: {error}"))?;
            verify_command_class(&class, &name, Some(interface))?;
            compiler.initializer(&class, initializer, false)?;
        }
    }
    if entrypoints.is_empty() {
        return Ok(None);
    }
    if compiler.translated.is_empty() {
        return Err("No hay comandos de Brigadier en los inicializadores Fabric".into());
    }
    Ok(Some(compiler.translated))
}

fn valid_class_name(name: &str, separator: char) -> bool {
    name.split(separator).all(|segment| {
        let mut chars = segment.bytes();
        let first = |ch: u8| ch.is_ascii_alphabetic() || matches!(ch, b'_' | b'$');
        chars.next().is_some_and(first) && chars.all(|ch| first(ch) || ch.is_ascii_digit())
    })
}

fn verify_command_class(class: &ClassFile<'_>, name: &str, interface: Option<&str>) -> Result<()> {
    let correct_interface = match (interface, class.interfaces.as_slice()) {
        (Some(expected), [only]) => &**only == expected,
        (None, []) => true,
        _ => false,
    };
    if &*class.this_class != name
        || class.super_class.as_deref() != Some("java/lang/Object")
        || !correct_interface
        || !class.fields.iter().all(|field| {
            field
                .access_flags
                .contains(FieldAccessFlags::STATIC | FieldAccessFlags::FINAL)
                && field
                    .attributes
                    .iter()
                    .any(|attribute| matches!(&attribute.data, AttributeData::ConstantValue(_)))
        })
        || class.methods.iter().any(|method| method.name == "<clinit>")
        || !class.access_flags.contains(ClassAccessFlags::PUBLIC)
        || class
            .access_flags
            .intersects(ClassAccessFlags::ABSTRACT | ClassAccessFlags::INTERFACE)
        || !(61..=69).contains(&class.major_version)
        || class.minor_version != 0
    {
        let role = if interface.is_some() {
            "de entrada"
        } else {
            "auxiliar"
        };
        return Err(format!("{name}: clase {role} fuera del contrato de comandos").into());
    }
    if interface.is_none() {
        return Ok(());
    }
    let code = opcodes(method(class, "<init>", "()V", false, 1, 1)?);
    if !matches!(code, [(_, Opcode::Aload(0)), (_, Opcode::Invokespecial(member)), (_, Opcode::Return)]
        if call(member, "java/lang/Object", "<init>", "()V"))
    {
        return Err(format!("{name}.<init>: constructor fuera del contrato").into());
    }
    Ok(())
}

struct RegistrationCompiler<'a, R> {
    archive: &'a mut zip::ZipArchive<R>,
    id: &'a str,
    version: &'a str,
    names: BTreeSet<String>,
    translated: Vec<Translation>,
    remaining: u8,
}

impl<R: Read + Seek> RegistrationCompiler<'_, R> {
    fn class_bytes(&mut self, name: &str) -> Result<Vec<u8>> {
        let path = format!("{name}.class");
        bytecode::read_entry(self.archive, &path, 64 * 1024)
            .map_err(|error| format!("{path}: {error}").into())
    }

    fn count_call(&mut self, class: &ClassFile<'_>, name: &str) -> Result<()> {
        self.remaining = self.remaining.checked_sub(1).ok_or_else(|| {
            format!(
                "{}.{name}: límite de llamadas de inicialización excedido",
                class.this_class
            )
        })?;
        Ok(())
    }

    fn initializer(
        &mut self,
        class: &ClassFile<'_>,
        name: &str,
        static_method: bool,
    ) -> Result<()> {
        self.count_call(class, name)?;
        let body = method(
            class,
            name,
            "()V",
            static_method,
            0,
            u16::from(!static_method),
        )?;
        let Some(((_, Opcode::Return), mut code)) = opcodes(body).split_last() else {
            return Err(format!(
                "{}.{name}: falta el retorno del inicializador",
                class.this_class
            )
            .into());
        };
        while let Some((offset, opcode)) = code.first() {
            if let Opcode::Invokestatic(helper) = opcode
                && helper.name_and_type.descriptor == "()V"
                && !helper.name_and_type.name.starts_with('<')
                && valid_class_name(&helper.class_name, '/')
            {
                self.call_helper(class, helper)?;
                code = &code[1..];
                continue;
            }
            let (register, rest) = match_registration(class, code, !static_method)
                .filter(|_| body.max_stack >= 2)
                .ok_or_else(|| format!(
                    "{}.{name}: bytecode @{offset}: se esperaba CommandRegistrationCallback.EVENT.register o un inicializador estático del JAR",
                    class.this_class
                ))?;
            self.register(class, register, RegisterArguments::Callback)?;
            code = rest;
        }
        Ok(())
    }

    fn call_helper(&mut self, caller: &ClassFile<'_>, helper: &MemberRef<'_>) -> Result<()> {
        let target = &helper.name_and_type.name;
        let owner: &str = &helper.class_name;
        if owner == &*caller.this_class {
            return self.initializer(caller, target, true);
        }
        let bytes = self.class_bytes(owner)?;
        let class = cafebabe::parse_class(&bytes).map_err(|error| format!("{owner}: {error}"))?;
        verify_command_class(&class, owner, None)?;
        if !class.methods.iter().any(|method| {
            &method.name == target
                && method.descriptor.to_string() == "()V"
                && method
                    .access_flags
                    .contains(MethodAccessFlags::PUBLIC | MethodAccessFlags::STATIC)
        }) {
            return Err(format!(
                "{owner}.{target}: se requiere un método auxiliar estático público"
            )
            .into());
        }
        self.initializer(&class, target, true)
    }

    fn register(
        &mut self,
        class: &ClassFile<'_>,
        target: CallbackTarget<'_>,
        arguments: RegisterArguments,
    ) -> Result<()> {
        let register = target.name;
        let name = &class.this_class;
        self.count_call(class, register)?;
        let body = target.body(class, arguments.descriptor(), 0, arguments.locals())?;
        let Some(((_, Opcode::Return), mut commands)) = opcodes(body).split_last() else {
            return Err(format!(
                "{name}.{register}: se esperaba retorno del registro de Brigadier"
            )
            .into());
        };
        if commands.is_empty() {
            return Err(format!("{name}.{register}: no hay comandos de Brigadier").into());
        }
        while let Some((offset, _)) = commands.first() {
            if let Some((call, rest)) =
                registration_helper(class, target, arguments, body, commands)
            {
                self.register_helper(class, call)?;
                commands = rest;
                continue;
            }
            let end = commands
                .iter()
                .position(|(_, op)| matches!(op, Opcode::Pop))
                .ok_or_else(|| {
                    format!("{name}.{register}: bytecode @{offset}: falta registro de Brigadier o delegación con el dispatcher original")
                })?
                + 1;
            let (command, tree) =
                command_declaration(class, target, &commands[..end], body.max_stack)?;
            if !self.names.insert(command.to_owned()) {
                return Err(format!(
                    "{name}.{register}: bytecode @{offset}: comando /{command} duplicado",
                )
                .into());
            }
            let mut callbacks = Vec::new();
            tree.collect_callbacks(&mut Vec::new(), &mut callbacks);
            for (path, execute) in callbacks {
                self.translated.push(translate_command(
                    class,
                    self.id,
                    self.version,
                    command,
                    tree.step.permission.unwrap_or(CommandPermission::Level(0)),
                    path,
                    execute,
                )?);
            }
            commands = &commands[end..];
        }
        Ok(())
    }

    fn register_helper(&mut self, caller: &ClassFile<'_>, call: RegisterCall<'_>) -> Result<()> {
        if call.owner == &*caller.this_class {
            return self.register(caller, call.target, call.arguments);
        }
        let bytes = self.class_bytes(call.owner)?;
        let class =
            cafebabe::parse_class(&bytes).map_err(|error| format!("{}: {error}", call.owner))?;
        verify_command_class(&class, call.owner, None)?;
        if !class.methods.iter().any(|method| {
            method.name == call.target.name
                && method.descriptor.to_string() == call.arguments.descriptor()
                && method
                    .access_flags
                    .contains(MethodAccessFlags::PUBLIC | MethodAccessFlags::STATIC)
        }) {
            return Err(format!(
                "{}.{}: se requiere un método de registro estático público",
                call.owner, call.target.name
            )
            .into());
        }
        self.register(&class, call.target, call.arguments)
    }
}

#[derive(Clone, Copy)]
enum RegisterArguments {
    Callback,
    Dispatcher,
}

impl RegisterArguments {
    fn descriptor(self) -> &'static str {
        match self {
            Self::Callback => REGISTER_SIGNATURE,
            Self::Dispatcher => DISPATCHER_SIGNATURE,
        }
    }

    fn locals(self) -> u16 {
        match self {
            Self::Callback => 3,
            Self::Dispatcher => 1,
        }
    }
}

struct RegisterCall<'a> {
    owner: &'a str,
    target: CallbackTarget<'a>,
    arguments: RegisterArguments,
}

fn registration_helper<'a, 'bytes>(
    class: &ClassFile<'_>,
    caller: CallbackTarget<'_>,
    available: RegisterArguments,
    body: &CodeData<'_>,
    code: &'a [Instruction<'bytes>],
) -> Option<(RegisterCall<'a>, &'a [Instruction<'bytes>])> {
    for arguments in [RegisterArguments::Dispatcher, RegisterArguments::Callback] {
        if arguments.locals() > available.locals() {
            continue;
        }
        for bound in [false, true] {
            if bound && !caller.bound {
                continue;
            }
            let first = u16::from(caller.bound && !bound);
            let total = arguments.locals() + u16::from(bound);
            if total > body.max_stack {
                continue;
            }
            let Some(((_, opcode), rest)) = code
                .get(usize::from(total)..)
                .and_then(|code| code.split_first())
            else {
                continue;
            };
            let member = match opcode {
                Opcode::Invokestatic(member) if !bound => member,
                Opcode::Invokevirtual(member) | Opcode::Invokespecial(member)
                    if bound && *member.class_name == *class.this_class =>
                {
                    member
                }
                _ => continue,
            };
            if member.name_and_type.descriptor == arguments.descriptor()
                && !member.name_and_type.name.starts_with('<')
                && valid_class_name(&member.class_name, '/')
                && code[..usize::from(total)].iter().zip(first..first + total)
                    .all(|((_, opcode), slot)| matches!(opcode, Opcode::Aload(actual) if *actual == slot))
            {
                let target = CallbackTarget { name: &member.name_and_type.name, bound };
                return Some((RegisterCall { owner: &member.class_name, target, arguments }, rest));
            }
        }
    }
    None
}

fn translate_command(
    class: &ClassFile<'_>,
    id: &str,
    version: &str,
    command: &str,
    permission: CommandPermission,
    path: Vec<CommandStep>,
    target: CallbackTarget<'_>,
) -> Result<Translation> {
    let execute = target.name;
    let arguments: Vec<_> = path
        .iter()
        .filter_map(|step| match &step.node {
            CommandNode::Integer(argument) => Some(argument.clone()),
            CommandNode::Literal(_) | CommandNode::Text { .. } => None,
        })
        .collect();
    let callback = target.body(class, RUN_SIGNATURE, 2, 1)?;
    let flight = if target.bound && arguments.is_empty() {
        flight::translate(class, execute, callback, &path)?
    } else {
        None
    };
    let normalized;
    let callback = if target.bound && flight.is_none() {
        normalized = without_receiver(class, execute, callback)?;
        &normalized
    } else {
        callback
    };
    let code = opcodes(callback);
    let (body, block, expected_block) = if let Some(flight) = flight {
        (Body::Flight(flight), None, None)
    } else if statistic::starts_with_player_read(callback) {
        if !arguments.is_empty() {
            return Err(format!(
                "{}.{execute}: la consulta de estadística requiere un literal sin argumentos",
                class.this_class
            )
            .into());
        }
        (
            Body::Statistic(statistic::translate(class, execute, callback)?),
            None,
            None,
        )
    } else {
        match world::translate(class, execute, &arguments, callback)? {
            Some(WorldCommand {
                body,
                block,
                expected_block,
            }) => (body, Some(block), expected_block),
            None => (
                Body::Message(command_body(class, execute, &arguments, callback, code)?),
                None,
                None,
            ),
        }
    };
    let statistic = match &body {
        Body::Statistic(body) => Some(body.statistic),
        _ => None,
    };
    let flight = match &body {
        Body::Flight(body) => Some(body.target.clone()),
        _ => None,
    };
    Ok(Translation {
        identity: FabricCommand {
            id: id.to_owned(),
            version: version.to_owned(),
            command: command.to_owned(),
            path,
            arguments,
            permission,
            block,
            expected_block,
            statistic,
            flight,
        },
        body,
    })
}

fn match_registration<'a, 'bytes>(
    class: &'a ClassFile<'bytes>,
    code: &'a [Instruction<'bytes>],
    has_receiver: bool,
) -> Option<(CallbackTarget<'a>, &'a [Instruction<'bytes>])> {
    let ((_, Opcode::Getstatic(event)), code) = code.split_first()? else {
        return None;
    };
    let (bound, code) = captured_receiver(code, has_receiver);
    let [
        (_, Opcode::Invokedynamic(listener)),
        (_, Opcode::Invokevirtual(register)),
        rest @ ..,
    ] = code
    else {
        return None;
    };
    if !call(
        event,
        REGISTER,
        "EVENT",
        "Lnet/fabricmc/fabric/api/event/Event;",
    ) || !call(register, FABRIC_EVENT, "register", "(Ljava/lang/Object;)V")
    {
        return None;
    }
    let target = callback_target(
        class,
        listener,
        "register",
        "()Lnet/fabricmc/fabric/api/command/v2/CommandRegistrationCallback;",
        REGISTER_SIGNATURE,
        bound,
    )?;
    Some((target, rest))
}

struct Builder<'a> {
    step: CommandStep,
    erased: bool,
    execute: Option<CallbackTarget<'a>>,
    children: Vec<Self>,
}

impl<'a> Builder<'a> {
    fn new(node: CommandNode) -> Self {
        Self {
            step: CommandStep {
                node,
                permission: None,
            },
            erased: false,
            execute: None,
            children: Vec::new(),
        }
    }

    fn owner(&self) -> &'static str {
        if self.erased {
            BASE_BUILDER
        } else {
            self.step.node.owner()
        }
    }

    fn collect_callbacks(
        &self,
        path: &mut Vec<CommandStep>,
        callbacks: &mut Vec<(Vec<CommandStep>, CallbackTarget<'a>)>,
    ) {
        if let Some(execute) = self.execute {
            callbacks.push((path.clone(), execute));
        }
        for child in &self.children {
            path.push(child.step.clone());
            child.collect_callbacks(path, callbacks);
            path.pop();
        }
    }
}

fn command_declaration<'a>(
    class: &'a ClassFile<'_>,
    target: CallbackTarget<'_>,
    commands: &'a [Instruction<'_>],
    max_stack: u16,
) -> Result<(&'a str, Builder<'a>)> {
    let name = target.name;
    let invalid = |offset| {
        format!(
            "{}.{name}: bytecode @{offset}: constructor de Brigadier fuera del contrato",
            class.this_class,
        )
    };
    let [
        (_, Opcode::Aload(dispatcher)),
        (_, literal),
        (_, Opcode::Invokestatic(builder)),
        body @ ..,
        (end, Opcode::Invokevirtual(register)),
        (_, Opcode::Pop),
    ] = commands
    else {
        return Err(invalid(commands.first().map_or(0, |(offset, _)| *offset)).into());
    };
    let start = commands[0].0;
    if max_stack < 3
        || *dispatcher != u16::from(target.bound)
        || !call(builder, COMMANDS, "literal", LITERAL_SIGNATURE)
        || !call(
            register,
            "com/mojang/brigadier/CommandDispatcher",
            "register",
            "(Lcom/mojang/brigadier/builder/LiteralArgumentBuilder;)Lcom/mojang/brigadier/tree/LiteralCommandNode;",
        )
    {
        return Err(invalid(start).into());
    }
    let command = string(literal)
        .filter(|name| valid_identifier(name, false))
        .ok_or_else(|| invalid(start))?;
    let mut stack = vec![Builder::new(CommandNode::Literal(command.to_owned()))];
    let capacity = usize::from(max_stack);
    let mut body = body;
    while let Some(((offset, _), _)) = body.split_first() {
        let (bound, instruction) = captured_receiver(body, target.bound);
        let Some(((_, op), tail)) = instruction.split_first() else {
            return Err(invalid(*offset).into());
        };
        if bound && !matches!(op, Opcode::Invokedynamic(_)) {
            return Err(invalid(*offset).into());
        }
        let depth = stack.len();
        let active = stack.last_mut().expect("root builder");
        let owner = active.owner();
        let bad = || invalid(*offset);
        body = match (op, tail) {
            (Opcode::Checkcast(ObjectArrayType::BinaryName(cast)), _)
                if active.erased && cast == active.step.node.owner() =>
            {
                active.erased = false;
                tail
            }
            (
                Opcode::Invokedynamic(listener),
                [(_, Opcode::Invokevirtual(executes)), rest @ ..],
            ) if capacity >= depth + 2
                && call(
                    executes,
                    owner,
                    "executes",
                    "(Lcom/mojang/brigadier/Command;)Lcom/mojang/brigadier/builder/ArgumentBuilder;",
                ) =>
            {
                if active.execute.is_some() {
                    return Err(format!(
                        "{}.{name}: bytecode @{offset}: callback duplicado",
                        class.this_class
                    )
                    .into());
                }
                active.execute = Some(
                    callback_target(
                        class,
                        listener,
                        "run",
                        "()Lcom/mojang/brigadier/Command;",
                        RUN_SIGNATURE,
                        bound,
                    )
                    .ok_or_else(bad)?,
                );
                active.erased = true;
                rest
            }
            (
                Opcode::Getstatic(level),
                [
                    (_, Opcode::Invokestatic(check)),
                    (_, Opcode::Invokevirtual(requires)),
                    rest @ ..,
                ],
            ) if capacity >= depth + 2
                && call(
                    check,
                    COMMANDS,
                    "hasPermission",
                    "(Lnet/minecraft/server/permissions/PermissionCheck;)Lnet/minecraft/server/permissions/PermissionProviderCheck;",
                )
                && call(
                    requires,
                    owner,
                    "requires",
                    "(Ljava/util/function/Predicate;)Lcom/mojang/brigadier/builder/ArgumentBuilder;",
                )
                && bytecode::matches_member(
                    level,
                    COMMANDS,
                    "Lnet/minecraft/server/permissions/PermissionCheck;",
                )
                && active.step.permission.is_none() =>
            {
                let level = match level.name_and_type.name.as_ref() {
                    "LEVEL_ALL" => 0,
                    "LEVEL_MODERATORS" => 1,
                    "LEVEL_GAMEMASTERS" => 2,
                    "LEVEL_ADMINS" => 3,
                    "LEVEL_OWNERS" => 4,
                    _ => return Err(bad().into()),
                };
                active.step.permission = Some(CommandPermission::Level(level));
                active.erased = true;
                rest
            }
            (Opcode::Invokedynamic(site), [(_, Opcode::Invokevirtual(requires)), rest @ ..])
                if !bound
                    && capacity >= depth + 2
                    && active.step.permission.is_none()
                    && call(
                        requires,
                        owner,
                        "requires",
                        "(Ljava/util/function/Predicate;)Lcom/mojang/brigadier/builder/ArgumentBuilder;",
                    ) =>
            {
                active.step.permission = Some(permission::operator_predicate(class, site)
                    .ok_or_else(|| format!(
                        "{}.{name}: bytecode @{offset}: predicado de permisos fuera del contrato",
                        class.this_class
                    ))?);
                active.erased = true;
                rest
            }
            (Opcode::Invokevirtual(then), _)
                if depth > 1
                    && call(
                        then,
                        stack[depth - 2].owner(),
                        "then",
                        "(Lcom/mojang/brigadier/builder/ArgumentBuilder;)Lcom/mojang/brigadier/builder/ArgumentBuilder;",
                    ) =>
            {
                let child = stack.pop().expect("child builder");
                let parent = stack.last_mut().expect("parent builder");
                if child.execute.is_none() && child.children.is_empty() {
                    return Err(format!(
                        "{}.{name}: bytecode @{offset}: rama sin callback",
                        class.this_class
                    )
                    .into());
                }
                let child_name = child.step.node.name();
                if parent
                    .children
                    .iter()
                    .any(|sibling| sibling.step.node.name() == child_name)
                {
                    return Err(format!(
                        "{}.{name}: bytecode @{offset}: rama {child_name:?} duplicada",
                        class.this_class
                    )
                    .into());
                }
                // Brigadier and Pumpkin use different iteration order for argument siblings.
                if !matches!(child.step.node, CommandNode::Literal(_))
                    && parent
                        .children
                        .iter()
                        .any(|sibling| !matches!(sibling.step.node, CommandNode::Literal(_)))
                {
                    return Err(format!(
                        "{}.{name}: bytecode @{offset}: argumentos hermanos fuera del contrato",
                        class.this_class
                    )
                    .into());
                }
                parent.children.push(child);
                parent.erased = true;
                tail
            }
            _ => {
                let label = string(op).ok_or_else(bad)?;
                if depth > 32 {
                    return Err(format!(
                        "{}.{name}: bytecode @{offset}: demasiados niveles de Brigadier",
                        class.this_class
                    )
                    .into());
                }
                if let [(_, Opcode::Invokestatic(literal)), rest @ ..] = tail
                    && call(literal, COMMANDS, "literal", LITERAL_SIGNATURE)
                    && capacity >= depth + 2
                    && valid_identifier(label, false)
                {
                    stack.push(Builder::new(CommandNode::Literal(label.to_owned())));
                    rest
                } else {
                    if !valid_identifier(label, true) {
                        return Err(bad().into());
                    }
                    let arguments = stack.iter().filter_map(|builder| match &builder.step.node {
                        CommandNode::Literal(_) => None,
                        node => Some(node.name()),
                    });
                    if arguments.clone().count() == MAX_INTEGER_ARGUMENTS {
                        return Err(format!(
                            "{}.{name}: demasiados argumentos de Brigadier",
                            class.this_class
                        )
                        .into());
                    }
                    if arguments.clone().any(|argument| argument == label) {
                        return Err(format!(
                            "{}.{name}: argumento {label:?} duplicado",
                            class.this_class
                        )
                        .into());
                    }
                    let (node, rest) = if let Some((argument, rest)) =
                        integer_argument(label, tail, capacity, depth - 1)
                    {
                        (CommandNode::Integer(argument), rest)
                    } else {
                        text_argument::declaration(class, label, tail, capacity, depth)
                            .ok_or_else(bad)?
                    };
                    stack.push(Builder::new(node));
                    rest
                }
            }
        };
    }
    let root = stack.pop().expect("root builder");
    if !stack.is_empty() || root.erased || (root.execute.is_none() && root.children.is_empty()) {
        return Err(invalid(*end).into());
    }
    Ok((command, root))
}

fn integer_argument<'a, 'bytes>(
    name: &str,
    code: &'a [Instruction<'bytes>],
    stack: usize,
    previous: usize,
) -> Option<(IntegerArgument, &'a [Instruction<'bytes>])> {
    let bound_count = code
        .iter()
        .take(3)
        .position(|(_, op)| matches!(op, Opcode::Invokestatic(_)))?;
    let [
        (_, Opcode::Invokestatic(integer)),
        (_, Opcode::Invokestatic(argument)),
        rest @ ..,
    ] = &code[bound_count..]
    else {
        return None;
    };
    let (min, max, descriptor) = match &code[..bound_count] {
        [] => (
            i32::MIN,
            i32::MAX,
            "()Lcom/mojang/brigadier/arguments/IntegerArgumentType;",
        ),
        [(_, min)] => (
            int_literal(min)?,
            i32::MAX,
            "(I)Lcom/mojang/brigadier/arguments/IntegerArgumentType;",
        ),
        [(_, min), (_, max)] => (
            int_literal(min)?,
            int_literal(max)?,
            "(II)Lcom/mojang/brigadier/arguments/IntegerArgumentType;",
        ),
        _ => return None,
    };
    (min <= max
        && stack >= previous + bound_count + 3
        && call(integer, INTEGER, "integer", descriptor)
        && call(argument, COMMANDS, "argument",
            "(Ljava/lang/String;Lcom/mojang/brigadier/arguments/ArgumentType;)Lcom/mojang/brigadier/builder/RequiredArgumentBuilder;"))
        .then(|| (IntegerArgument { name: name.to_owned(), min, max }, rest))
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

fn read_argument(instructions: &[Instruction<'_>], arguments: &[IntegerArgument]) -> Option<usize> {
    let [
        (_, Opcode::Aload(0)),
        (_, literal),
        (_, Opcode::Invokestatic(get)),
        ..,
    ] = instructions
    else {
        return None;
    };
    if !call(
        get,
        INTEGER,
        "getInteger",
        "(Lcom/mojang/brigadier/context/CommandContext;Ljava/lang/String;)I",
    ) {
        return None;
    }
    let name = string(literal)?;
    arguments.iter().position(|argument| argument.name == name)
}

fn command_body(
    class: &ClassFile<'_>,
    name: &str,
    arguments: &[IntegerArgument],
    parsed: &CodeData<'_>,
    code: &[Instruction<'_>],
) -> Result<CommandBody> {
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
    let read = |instructions: &[Instruction<'_>]| read_argument(instructions, arguments);
    let mut program = IntProgram::new(parsed.max_locals);
    let translate_error = |error| format!("{}.{name}: {error}", class.this_class);
    if !program
        .translate(&code[..beginning], parsed.max_stack, read)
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
            let (prefix, suffix) =
                concat_template(class, site, "(I)Ljava/lang/String;").ok_or_else(invalid)?;
            let values = program
                .translate(expression, parsed.max_stack - 1, read)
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
        .translate(expression, parsed.max_stack, read)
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

fn concat_template<'a>(
    class: &'a ClassFile<'_>,
    site: &InvokeDynamic<'_>,
    descriptor: &str,
) -> Option<(&'a str, &'a str)> {
    let (prefix, suffix) = concat_recipe(class, site, descriptor)?.split_once('\u{1}')?;
    (!suffix.contains('\u{1}')).then_some((prefix, suffix))
}

fn concat_recipe<'a>(
    class: &'a ClassFile<'_>,
    site: &InvokeDynamic<'_>,
    descriptor: &str,
) -> Option<&'a str> {
    const NAME: &str = "makeConcatWithConstants";
    const DESCRIPTOR: &str = concat!(
        "(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;",
        "Ljava/lang/invoke/MethodType;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/invoke/CallSite;"
    );
    let bootstrap = bootstrap(class, site)?;
    let handle = &bootstrap.method;
    if site.name_and_type.name != NAME
        || site.name_and_type.descriptor != descriptor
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
    (recipe.len() <= 4096 && !recipe.contains('\u{2}')).then_some(recipe.as_ref())
}

enum MethodKind {
    Static,
    PublicInstance,
    Bound,
}

fn method<'a, 'bytes>(
    class: &'a ClassFile<'bytes>,
    name: &str,
    descriptor: &str,
    static_method: bool,
    stack: u16,
    locals: u16,
) -> Result<&'a CodeData<'bytes>> {
    let kind = if static_method {
        MethodKind::Static
    } else {
        MethodKind::PublicInstance
    };
    verified_method(class, name, descriptor, kind, stack, locals)
}

fn verified_method<'a, 'bytes>(
    class: &'a ClassFile<'bytes>,
    name: &str,
    descriptor: &str,
    kind: MethodKind,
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
    let static_method = matches!(kind, MethodKind::Static);
    let mut entries = class
        .methods
        .iter()
        .filter(|method| method.name == name && method.descriptor.to_string() == descriptor);
    let method = entries
        .next()
        .filter(|method| {
            (!matches!(kind, MethodKind::PublicInstance)
                || method.access_flags.contains(Flags::PUBLIC))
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

#[derive(Clone, Copy)]
struct CallbackTarget<'a> {
    name: &'a str,
    bound: bool,
}

impl CallbackTarget<'_> {
    fn body<'a, 'bytes>(
        self,
        class: &'a ClassFile<'bytes>,
        signature: &str,
        stack: u16,
        locals: u16,
    ) -> Result<&'a CodeData<'bytes>> {
        let kind = if self.bound {
            MethodKind::Bound
        } else {
            MethodKind::Static
        };
        verified_method(
            class,
            self.name,
            signature,
            kind,
            stack,
            locals + u16::from(self.bound),
        )
    }
}

fn captured_receiver<'a, 'bytes>(
    code: &'a [Instruction<'bytes>],
    has_receiver: bool,
) -> (bool, &'a [Instruction<'bytes>]) {
    if has_receiver && let [(_, Opcode::Aload(0)), rest @ ..] = code {
        (true, rest)
    } else {
        (false, code)
    }
}

fn without_receiver<'bytes>(
    class: &ClassFile<'_>,
    name: &str,
    body: &CodeData<'bytes>,
) -> Result<CodeData<'bytes>> {
    // Keep instruction offsets and shift the verified argument/local view down by one.
    let mut instructions = opcodes(body).to_vec();
    for (offset, opcode) in &mut instructions {
        let slot = match opcode {
            Opcode::Aload(slot)
            | Opcode::Astore(slot)
            | Opcode::Iload(slot)
            | Opcode::Istore(slot)
            | Opcode::Lload(slot)
            | Opcode::Lstore(slot)
            | Opcode::Fload(slot)
            | Opcode::Fstore(slot)
            | Opcode::Dload(slot)
            | Opcode::Dstore(slot)
            | Opcode::Iinc(slot, _)
            | Opcode::Ret(slot) => slot,
            _ => continue,
        };
        *slot = slot.checked_sub(1).ok_or_else(|| {
            format!(
                "{}.{name}: bytecode @{offset}: el callback usa el receptor",
                class.this_class
            )
        })?;
    }
    Ok(CodeData {
        max_stack: body.max_stack,
        max_locals: body.max_locals - 1,
        code: body.code,
        bytecode: Some(ByteCode {
            opcodes: instructions,
        }),
        exception_table: Vec::new(),
        attributes: Vec::new(),
    })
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

fn callback_target<'a>(
    class: &'a ClassFile<'_>,
    site: &InvokeDynamic<'_>,
    name: &str,
    free_descriptor: &str,
    method: &str,
    bound: bool,
) -> Option<CallbackTarget<'a>> {
    let descriptor = if bound {
        let descriptor = site.name_and_type.descriptor.as_ref();
        let (receiver, result) = descriptor.strip_prefix("(L")?.split_once(";)")?;
        if receiver != &*class.this_class || free_descriptor.strip_prefix("()")? != result {
            return None;
        }
        descriptor
    } else {
        free_descriptor
    };
    let name = lambda_with_receiver(class, site, name, descriptor, [method; 3], bound)?;
    Some(CallbackTarget { name, bound })
}

fn lambda_contract<'a>(
    class: &'a ClassFile<'_>,
    site: &InvokeDynamic<'_>,
    name: &str,
    descriptor: &str,
    [erased, method, concrete]: [&str; 3],
) -> Option<&'a str> {
    lambda_with_receiver(
        class,
        site,
        name,
        descriptor,
        [erased, method, concrete],
        false,
    )
}

fn lambda_with_receiver<'a>(
    class: &'a ClassFile<'_>,
    site: &InvokeDynamic<'_>,
    name: &str,
    descriptor: &str,
    [erased, method, concrete]: [&str; 3],
    bound: bool,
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
        && if bound {
            matches!(
                target.kind,
                ReferenceKind::InvokeVirtual | ReferenceKind::InvokeSpecial
            )
        } else {
            matches!(target.kind, ReferenceKind::InvokeStatic)
        }
        && *target.class_name == *class.this_class
        && !target.member_ref.name.starts_with('<')
        && target.member_ref.descriptor == method
        && sam == erased
        && instance == concrete)
        .then_some(&target.member_ref.name)
}

fn string<'a>(opcode: &'a Opcode<'_>) -> Option<&'a str> {
    match opcode {
        Opcode::Ldc(Loadable::LiteralConstant(LiteralConstant::String(text)))
        | Opcode::LdcW(Loadable::LiteralConstant(LiteralConstant::String(text))) => Some(text),
        _ => None,
    }
}

fn emit(commands: &[Translation], isa: Arc<dyn TargetIsa>) -> Result<Vec<u8>> {
    let mut object = native::new_module(isa)?;
    for (index, command) in commands.iter().enumerate() {
        emit_command(&mut object, &command.body, index)?;
    }
    Ok(object.finish().emit()?)
}

fn emit_command(object: &mut ObjectModule, body: &Body, index: usize) -> Result<()> {
    let config = object.target_config();
    let pointer = config.pointer_type();
    let mut context = object.make_context();
    context
        .func
        .signature
        .params
        .extend([pointer, types::I32, pointer, pointer].map(AbiParam::new));
    context
        .func
        .signature
        .returns
        .push(AbiParam::new(types::I32));
    let function = object.declare_function(
        &command_symbol(index),
        Linkage::Export,
        &context.func.signature,
    )?;
    context.func.name = UserFuncName::user(0, function.as_u32());
    let mut front = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut context.func, &mut front);
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    let [argument, phase, output, payload]: [_; 4] = builder.block_params(entry).try_into()?;
    let args = [argument, output, payload];
    match body {
        Body::Message(body) => emit_message(
            object,
            &mut builder,
            &format!("command_text_{index}"),
            body,
            args,
        )?,
        Body::Statistic(body) => {
            emit_text(
                object,
                &mut builder,
                &format!("statistic_text_{index}"),
                &body.text,
                output,
            )?;
            body.emit(&mut builder, argument, payload);
        }
        Body::Flight(body) => body.emit(object, &mut builder, index, args)?,
        Body::SetBlock(position) => {
            position.emit(&mut builder, argument, payload);
            let result = builder.ins().iconst(types::I32, 0);
            builder.ins().return_(&[result]);
        }
        Body::CheckBlock {
            position,
            matched,
            unmatched,
        } => {
            let query = builder.create_block();
            let reply = builder.create_block();
            let yes = builder.create_block();
            let no = builder.create_block();
            let initial = builder
                .ins()
                .icmp_imm_s(IntCC::Equal, phase, i64::from(START));
            builder.ins().brif(initial, query, &[], reply, &[]);

            builder.switch_to_block(query);
            position.emit(&mut builder, argument, payload);
            let result = builder.ins().iconst(types::I32, 0);
            builder.ins().return_(&[result]);

            builder.switch_to_block(reply);
            let equal = builder
                .ins()
                .icmp_imm_s(IntCC::Equal, phase, i64::from(MATCHED));
            builder.ins().brif(equal, yes, &[], no, &[]);

            builder.switch_to_block(yes);
            emit_message(
                object,
                &mut builder,
                &format!("matched_text_{index}"),
                matched,
                args,
            )?;
            builder.switch_to_block(no);
            emit_message(
                object,
                &mut builder,
                &format!("unmatched_text_{index}"),
                unmatched,
                args,
            )?;
        }
    }
    builder.seal_all_blocks();
    builder.finalize(config);
    object.define_function(function, &mut context)?;
    Ok(())
}

fn emit_message(
    object: &mut ObjectModule,
    builder: &mut FunctionBuilder<'_>,
    name: &str,
    body: &CommandBody,
    [argument, output, payload]: [IrValue; 3],
) -> Result<()> {
    emit_text(object, builder, name, &body.message, output)?;
    let values = body.program.emit(builder, argument);
    if let Some((id, _)) = body.number {
        let value = builder.ins().sextend(types::I64, values[id]);
        builder.ins().store(MemFlagsData::new(), value, payload, 0);
    }
    builder.ins().return_(&[values[body.result]]);
    Ok(())
}

fn emit_text(
    object: &mut ObjectModule,
    builder: &mut FunctionBuilder<'_>,
    name: &str,
    text: &str,
    output: IrValue,
) -> Result<()> {
    let data = object.declare_data(name, Linkage::Local, false, false)?;
    let mut description = DataDescription::new();
    let mut message = text.as_bytes().to_vec();
    message.push(0);
    description.define(message.into_boxed_slice());
    object.define_data(data, &description)?;
    let address = object.declare_data_in_func(data, builder.func);
    let text = builder
        .ins()
        .symbol_value(object.target_config().pointer_type(), address);
    builder.ins().store(MemFlagsData::new(), text, output, 0);
    Ok(())
}

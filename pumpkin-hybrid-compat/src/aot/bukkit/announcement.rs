use super::call;
use crate::Result;
use cafebabe::{
    ClassFile,
    attributes::AttributeData,
    bytecode::Opcode,
    constant_pool::{BootstrapArgument, InvokeDynamic, LiteralConstant, Loadable, ReferenceKind},
};
use cranelift_codegen::ir::{AbiParam, InstBuilder, UserFuncName, types};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_module::{DataDescription, Linkage, Module};
use cranelift_object::ObjectModule;
use std::ffi::c_void;

const STRING: &str = "Ljava/lang/String;";
const COLOR: &str = "org/bukkit/ChatColor";
const PLAYER: &str = "org/bukkit/entity/Player";
const CONCAT: &str = "makeConcatWithConstants";
const CONCAT_BOOTSTRAP: &str = concat!(
    "(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;",
    "Ljava/lang/invoke/MethodType;Ljava/lang/String;[Ljava/lang/Object;)",
    "Ljava/lang/invoke/CallSite;"
);

const KEEP: i32 = 0;
const SUPPRESS: i32 = 1;
const REPLACE: i32 = 2;

pub enum BukkitAnnouncement {
    Keep,
    Suppress,
    Replace(String),
}

pub(super) enum Effect {
    Keep,
    Suppress,
    Replace(Vec<Part>),
}

pub(super) enum Part {
    Literal(String),
    Username,
}

enum Value {
    Event,
    Player,
    Color(&'static str),
    Null,
    Text(Vec<Part>),
}

pub(super) fn effect(
    class: &ClassFile<'_>,
    owner: &str,
    setter: &str,
    code: &[(usize, Opcode<'_>)],
    max_stack: u16,
    invalid: impl Fn(usize) -> String,
) -> Result<Effect> {
    let mut stack = Vec::new();
    let mut effect = Effect::Keep;
    let mut updated = false;
    for (index, &(offset, ref opcode)) in code.iter().enumerate() {
        match opcode {
            Opcode::Nop => {}
            Opcode::Aload(1) => stack.push(Value::Event),
            Opcode::AconstNull => stack.push(Value::Null),
            Opcode::Ldc(Loadable::LiteralConstant(LiteralConstant::String(literal)))
            | Opcode::LdcW(Loadable::LiteralConstant(LiteralConstant::String(literal))) => {
                stack.push(Value::Text(vec![Part::Literal(literal.to_string())]));
            }
            Opcode::Getstatic(member)
                if super::matches_member(member, COLOR, "Lorg/bukkit/ChatColor;") =>
            {
                let color =
                    legacy_color(&member.name_and_type.name).ok_or_else(|| invalid(offset))?;
                stack.push(Value::Color(color));
            }
            Opcode::Invokestatic(member)
                if call(
                    member,
                    "java/lang/String",
                    "valueOf",
                    "(Ljava/lang/Object;)Ljava/lang/String;",
                ) =>
            {
                let Some(Value::Color(code)) = stack.pop() else {
                    return Err(invalid(offset).into());
                };
                stack.push(Value::Text(vec![Part::Literal(code.to_owned())]));
            }
            Opcode::Invokevirtual(member)
                if call(member, owner, "getPlayer", "()Lorg/bukkit/entity/Player;")
                    && matches!(stack.pop(), Some(Value::Event)) =>
            {
                stack.push(Value::Player);
            }
            Opcode::Invokeinterface(member, 1)
                if call(member, PLAYER, "getName", "()Ljava/lang/String;")
                    && matches!(stack.pop(), Some(Value::Player)) =>
            {
                stack.push(Value::Text(vec![Part::Username]));
            }
            Opcode::Invokedynamic(site) => {
                let parts = concat(class, site, &mut stack).ok_or_else(|| invalid(offset))?;
                stack.push(Value::Text(parts));
            }
            Opcode::Invokevirtual(member)
                if !updated && call(member, owner, setter, "(Ljava/lang/String;)V") =>
            {
                effect = match (stack.pop(), stack.pop()) {
                    (Some(Value::Null), Some(Value::Event)) => Effect::Suppress,
                    (Some(Value::Text(parts)), Some(Value::Event)) => Effect::Replace(parts),
                    _ => return Err(invalid(offset).into()),
                };
                updated = true;
            }
            Opcode::Return if stack.is_empty() && index + 1 == code.len() => return Ok(effect),
            _ => return Err(invalid(offset).into()),
        }
        if stack.len() > usize::from(max_stack) {
            return Err(invalid(offset).into());
        }
    }
    Err(invalid(code.last().map_or(0, |entry| entry.0)).into())
}

fn legacy_color(name: &str) -> Option<&'static str> {
    Some(match name {
        "BLACK" => "§0",
        "DARK_BLUE" => "§1",
        "DARK_GREEN" => "§2",
        "DARK_AQUA" => "§3",
        "DARK_RED" => "§4",
        "DARK_PURPLE" => "§5",
        "GOLD" => "§6",
        "GRAY" => "§7",
        "DARK_GRAY" => "§8",
        "BLUE" => "§9",
        "GREEN" => "§a",
        "AQUA" => "§b",
        "RED" => "§c",
        "LIGHT_PURPLE" => "§d",
        "YELLOW" => "§e",
        "WHITE" => "§f",
        "MAGIC" => "§k",
        "BOLD" => "§l",
        "STRIKETHROUGH" => "§m",
        "UNDERLINE" => "§n",
        "ITALIC" => "§o",
        "RESET" => "§r",
        _ => return None,
    })
}

fn concat(
    class: &ClassFile<'_>,
    site: &InvokeDynamic<'_>,
    stack: &mut Vec<Value>,
) -> Option<Vec<Part>> {
    let bootstrap = class
        .attributes
        .iter()
        .find_map(|attribute| match &attribute.data {
            AttributeData::BootstrapMethods(methods) => methods.get(usize::from(site.attr_index)),
            _ => None,
        })?;
    let handle = &bootstrap.method;
    if site.name_and_type.name != CONCAT
        || !matches!(handle.kind, ReferenceKind::InvokeStatic)
        || handle.class_name != "java/lang/invoke/StringConcatFactory"
        || handle.member_ref.name != CONCAT
        || handle.member_ref.descriptor != CONCAT_BOOTSTRAP
    {
        return None;
    }
    let [BootstrapArgument::LiteralConstant(LiteralConstant::String(recipe))] =
        bootstrap.arguments.as_slice()
    else {
        return None;
    };
    if recipe.contains('\u{2}') {
        return None;
    }
    let mut parameters = site
        .name_and_type
        .descriptor
        .strip_prefix('(')?
        .strip_suffix(")Ljava/lang/String;")?;
    let mut count = 0;
    while let Some(rest) = parameters.strip_prefix(STRING) {
        count += 1;
        parameters = rest;
    }
    if !parameters.is_empty() {
        return None;
    }
    let mut arguments = stack.split_off(stack.len().checked_sub(count)?).into_iter();
    let mut text = Vec::new();
    for (index, literal) in recipe.split('\u{1}').enumerate() {
        if index > 0 {
            let Value::Text(parts) = arguments.next()? else {
                return None;
            };
            for part in parts {
                append_part(&mut text, part);
            }
        }
        if !literal.is_empty() {
            append_part(&mut text, Part::Literal(literal.to_owned()));
        }
        // Nested recipes can expand constants. Keep compilation and generated data bounded.
        if text.len() > 128
            || text
                .iter()
                .filter_map(|part| match part {
                    Part::Literal(value) => Some(value.len()),
                    Part::Username => None,
                })
                .sum::<usize>()
                > 4096
        {
            return None;
        }
    }
    arguments.next().is_none().then_some(text)
}

fn append_part(text: &mut Vec<Part>, part: Part) {
    match (text.last_mut(), part) {
        (Some(Part::Literal(previous)), Part::Literal(next)) => previous.push_str(&next),
        (_, part) => text.push(part),
    }
}

type Append = unsafe extern "C" fn(*mut c_void, *const u8, usize);
pub(super) type Callback = unsafe extern "C" fn(*mut c_void, Append, *const u8, usize) -> i32;

unsafe extern "C" fn append(output: *mut c_void, data: *const u8, len: usize) {
    // SAFETY: invoke lends a Vec and the compiled callback passes either the borrowed
    // username or read-only data from the loaded ELF, with the corresponding byte length.
    unsafe {
        (&mut *output.cast::<Vec<u8>>()).extend_from_slice(std::slice::from_raw_parts(data, len));
    }
}

pub(super) fn invoke(callback: Callback, username: &str) -> Result<BukkitAnnouncement> {
    let mut output = Vec::new();
    // SAFETY: emit supplies this signature and only invokes append synchronously.
    let status = unsafe {
        callback(
            (&mut output as *mut Vec<u8>).cast(),
            append,
            username.as_ptr(),
            username.len(),
        )
    };
    match status {
        KEEP => Ok(BukkitAnnouncement::Keep),
        SUPPRESS => Ok(BukkitAnnouncement::Suppress),
        REPLACE => Ok(BukkitAnnouncement::Replace(String::from_utf8(output)?)),
        _ => Err(format!("Estado de evento Bukkit AOT desconocido: {status}").into()),
    }
}

pub(super) fn emit(object: &mut ObjectModule, symbol: &str, effect: &Effect) -> Result<()> {
    let config = object.target_config();
    let pointer = config.pointer_type();
    let mut context = object.make_context();
    context
        .func
        .signature
        .params
        .extend([pointer; 4].map(AbiParam::new));
    context
        .func
        .signature
        .returns
        .push(AbiParam::new(types::I32));
    let function = object.declare_function(symbol, Linkage::Export, &context.func.signature)?;
    context.func.name = UserFuncName::user(0, function.as_u32());

    let mut append_signature = object.make_signature();
    append_signature
        .params
        .extend([pointer; 3].map(AbiParam::new));
    let mut front = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut context.func, &mut front);
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    builder.seal_block(entry);
    let status = match effect {
        Effect::Keep => KEEP,
        Effect::Suppress => SUPPRESS,
        Effect::Replace(parts) => {
            let params = builder.block_params(entry);
            let (output, append, name, name_len) = (params[0], params[1], params[2], params[3]);
            let signature = builder.import_signature(append_signature);
            for (index, part) in parts.iter().enumerate() {
                let (bytes, len) = match part {
                    Part::Username => (name, name_len),
                    Part::Literal(text) if text.is_empty() => continue,
                    Part::Literal(text) => {
                        let data = object.declare_data(
                            &format!("{symbol}_text_{index}"),
                            Linkage::Local,
                            false,
                            false,
                        )?;
                        let mut description = DataDescription::new();
                        description.define(text.as_bytes().into());
                        object.define_data(data, &description)?;
                        let address = object.declare_data_in_func(data, builder.func);
                        let bytes = builder.ins().symbol_value(pointer, address);
                        let len = builder.ins().iconst(pointer, i64::try_from(text.len())?);
                        (bytes, len)
                    }
                };
                builder
                    .ins()
                    .call_indirect(signature, append, &[output, bytes, len]);
            }
            REPLACE
        }
    };
    let result = builder.ins().iconst(types::I32, i64::from(status));
    builder.ins().return_(&[result]);
    builder.finalize(config);
    object.define_function(function, &mut context)?;
    Ok(())
}

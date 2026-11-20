use super::{
    BRIGADIER_CONTEXT, Body, IntegerArgument, SOURCE, bytecode, call, command_body, opcodes,
    read_argument,
};
use crate::{
    Result,
    aot::{flow::Instruction, integer::IntProgram},
};
use cafebabe::{
    ClassFile,
    attributes::CodeData,
    bytecode::Opcode,
    constant_pool::{MemberRef, ObjectArrayType},
};
use cranelift_codegen::ir::{InstBuilder, MemFlagsData, Value, types};
use cranelift_frontend::FunctionBuilder;

const LEVEL: &str = "net/minecraft/server/level/ServerLevel";
const BLOCK: &str = "net/minecraft/world/level/block/Block";
const STATE: &str = "net/minecraft/world/level/block/state/BlockState";
const POS: &str = "net/minecraft/core/BlockPos";

pub(super) struct PositionExpression {
    coordinates: [usize; 3],
    program: IntProgram,
}

impl PositionExpression {
    pub(super) fn emit(&self, builder: &mut FunctionBuilder<'_>, input: Value, output: Value) {
        let values = self.program.emit(builder, input);
        for (id, offset) in self.coordinates.iter().zip([0, 8, 16]) {
            let value = builder.ins().sextend(types::I64, values[*id]);
            builder
                .ins()
                .store(MemFlagsData::new(), value, output, offset);
        }
    }
}

pub(super) struct WorldCommand {
    pub body: Body,
    pub block: String,
    pub expected_block: Option<String>,
}

pub(super) fn translate(
    class: &ClassFile<'_>,
    name: &str,
    arguments: &[IntegerArgument],
    body: &CodeData<'_>,
) -> Result<Option<WorldCommand>> {
    let [
        (_, Opcode::Aload(0)),
        (_, Opcode::Invokevirtual(source)),
        (_, Opcode::Checkcast(ObjectArrayType::BinaryName(cast))),
        (_, Opcode::Invokevirtual(level)),
        rest @ ..,
    ] = opcodes(body)
    else {
        return Ok(None);
    };
    if !call(
        source,
        BRIGADIER_CONTEXT,
        "getSource",
        "()Ljava/lang/Object;",
    ) || cast != SOURCE
        || !call(
            level,
            SOURCE,
            "getLevel",
            "()Lnet/minecraft/server/level/ServerLevel;",
        )
    {
        return Ok(None);
    }
    if let Some(((_, Opcode::Astore(level_slot)), rest)) = rest.split_first() {
        return conditional_write(class, name, arguments, body, *level_slot, rest).map(Some);
    }
    let (position, rest) = block_pos(class, name, arguments, body, rest, None)?;
    let (block, body) = if let [
        (_, Opcode::Invokevirtual(get)),
        (_, Opcode::Getstatic(block)),
        (_, Opcode::Invokevirtual(is)),
        (condition, Opcode::Ifeq(jump)),
        arms @ ..,
    ] = rest
        && is_block(get, is)
    {
        let invalid = || {
            format!(
                "{}.{name}@{condition}: destino de la rama de bloques inválido",
                class.this_class
            )
        };
        let target = condition
            .checked_add_signed(*jump as isize)
            .ok_or_else(invalid)?;
        let split = arms
            .binary_search_by_key(&target, |row| row.0)
            .map_err(|_| invalid())?;
        let (matched, unmatched) = arms.split_at(split);
        let matched = command_body(class, name, arguments, body, matched)?;
        let unmatched = command_body(class, name, arguments, body, unmatched)?;
        (
            block,
            Body::CheckBlock {
                position,
                matched,
                unmatched,
            },
        )
    } else if let Some(block) = write_target(rest) {
        (block, Body::SetBlock(position))
    } else {
        return Err(format!(
            "{}.{name}: se esperaba Level.setBlockAndUpdate o getBlockState(...).is(Blocks.…)",
            class.this_class
        )
        .into());
    };
    Ok(Some(WorldCommand {
        body,
        block: block_name(class, name, block)?,
        expected_block: None,
    }))
}

fn block_pos<'a, 'bytes>(
    class: &ClassFile<'_>,
    name: &str,
    arguments: &[IntegerArgument],
    body: &CodeData<'_>,
    code: &'a [Instruction<'bytes>],
    level_slot: Option<u16>,
) -> Result<(PositionExpression, &'a [Instruction<'bytes>])> {
    let invalid = || {
        format!(
            "{}.{name}: se esperaba BlockPos con tres enteros",
            class.this_class
        )
    };
    let [(_, Opcode::New(position)), (_, Opcode::Dup), tail @ ..] = code else {
        return Err(invalid().into());
    };
    let reserved_stack = if level_slot.is_some() { 2 } else { 3 };
    if position != POS || body.max_stack < reserved_stack + 3 {
        return Err(invalid().into());
    }
    let end = tail.iter().position(|(_, op)| {
        matches!(op, Opcode::Invokespecial(init) if call(init, POS, "<init>", "(III)V"))
    }).ok_or_else(invalid)?;
    let expression = &tail[..end];
    if level_slot.is_some_and(|slot| {
        expression.iter().any(|(_, op)|
        matches!(op, Opcode::Istore(index) | Opcode::Iinc(index, _) if *index == slot))
    }) {
        return Err(invalid().into());
    }
    let mut program = IntProgram::new(body.max_locals);
    let coordinates = program
        .translate(expression, body.max_stack - reserved_stack, |code| {
            read_argument(code, arguments)
        })
        .map_err(|error| format!("{}.{name}: {error}", class.this_class))?
        .try_into()
        .map_err(|_| invalid())?;
    Ok((
        PositionExpression {
            coordinates,
            program,
        },
        &tail[end + 1..],
    ))
}

fn conditional_write(
    class: &ClassFile<'_>,
    name: &str,
    arguments: &[IntegerArgument],
    body: &CodeData<'_>,
    level_slot: u16,
    code: &[Instruction<'_>],
) -> Result<WorldCommand> {
    let invalid = || {
        format!(
            "{}.{name}: la consulta y la escritura deben usar el mismo nivel y BlockPos",
            class.this_class
        )
    };
    if level_slot == 0 || level_slot >= body.max_locals {
        return Err(invalid().into());
    }
    let (position, rest) = block_pos(class, name, arguments, body, code, Some(level_slot))?;
    let [
        (_, Opcode::Astore(pos_slot)),
        (_, Opcode::Aload(read_level)),
        (_, Opcode::Aload(read_pos)),
        (_, Opcode::Invokevirtual(get)),
        (_, Opcode::Getstatic(expected)),
        (_, Opcode::Invokevirtual(is)),
        (test, Opcode::Ifeq(miss)),
        (_, Opcode::Aload(write_level)),
        (_, Opcode::Aload(write_pos)),
        write @ ..,
        (zero, Opcode::Iconst0),
        (_, Opcode::Ireturn),
    ] = rest
    else {
        return Err(invalid().into());
    };
    if *pos_slot == 0
        || *pos_slot >= body.max_locals
        || *pos_slot == level_slot
        || *read_level != level_slot
        || *write_level != level_slot
        || *read_pos != *pos_slot
        || *write_pos != *pos_slot
        || !is_block(get, is)
        || test.checked_add_signed(*miss as isize) != Some(*zero)
    {
        return Err(invalid().into());
    }
    let target = write_target(write).ok_or_else(invalid)?;
    Ok(WorldCommand {
        body: Body::SetBlock(position),
        expected_block: Some(block_name(class, name, expected)?),
        block: block_name(class, name, target)?,
    })
}

fn is_block(get: &MemberRef<'_>, is: &MemberRef<'_>) -> bool {
    call(
        get,
        LEVEL,
        "getBlockState",
        "(Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/level/block/state/BlockState;",
    ) && call(is, STATE, "is", "(Ljava/lang/Object;)Z")
}

fn write_target<'a, 'bytes>(code: &'a [Instruction<'bytes>]) -> Option<&'a MemberRef<'bytes>> {
    let [
        (_, Opcode::Getstatic(block)),
        (_, Opcode::Invokevirtual(default_state)),
        (_, Opcode::Invokevirtual(write)),
        (test, Opcode::Ifeq(unchanged)),
        (_, Opcode::Iconst1),
        (skip, Opcode::Goto(done)),
        (zero, Opcode::Iconst0),
        (ret, Opcode::Ireturn),
    ] = code
    else {
        return None;
    };
    (call(
        default_state,
        BLOCK,
        "defaultBlockState",
        "()Lnet/minecraft/world/level/block/state/BlockState;",
    ) && call(
        write,
        LEVEL,
        "setBlockAndUpdate",
        "(Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/level/block/state/BlockState;)Z",
    ) && test.checked_add_signed(*unchanged as isize) == Some(*zero)
        && skip.checked_add_signed(*done as isize) == Some(*ret))
    .then_some(block)
}

fn block_name(class: &ClassFile<'_>, method: &str, block: &MemberRef<'_>) -> Result<String> {
    let field = block.name_and_type.name.as_ref();
    if !bytecode::matches_member(
        block,
        "net/minecraft/world/level/block/Blocks",
        "Lnet/minecraft/world/level/block/Block;",
    ) || field.is_empty()
        || !field
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
    {
        return Err(format!(
            "{}.{method}: se esperaba una constante vanilla de Blocks",
            class.this_class
        )
        .into());
    }
    Ok(field.to_ascii_lowercase())
}

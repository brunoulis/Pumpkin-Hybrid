use super::{
    BRIGADIER_CONTEXT, SOURCE, call, concat_template, lambda_contract, method, opcodes, string,
};
use crate::{
    Result,
    aot::integer::{LongExpression, LongOperation, Operand, int_literal},
};
use cafebabe::{ClassFile, attributes::CodeData, bytecode::Opcode, constant_pool::ObjectArrayType};
use cranelift_codegen::ir::{InstBuilder, MemFlagsData, Value, types};
use cranelift_frontend::FunctionBuilder;
use std::fmt::Write;

const STATS: &str = "net/minecraft/stats/Stats";
const PLAYER: &str = "net/minecraft/server/level/ServerPlayer";
const TEXT: &str = "net/minecraft/network/chat/Component";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FabricStatistic {
    PlayTime,
    TotalWorldTime,
    Deaths,
    PlayerKills,
    MobKills,
}

pub(super) struct StatisticBody {
    pub(super) statistic: FabricStatistic,
    pub(super) text: String,
    split: usize,
    format: Vec<FormatPart>,
    operations: Vec<LongOperation<usize>>,
    outputs: Vec<usize>,
    result: i32,
    broadcast: bool,
}

#[derive(Clone)]
enum FormatPart {
    Text(String),
    Number(usize),
}

pub(super) struct StatisticLayout {
    pub(super) len: usize,
    pub(super) broadcast: bool,
    split: usize,
    format: Vec<FormatPart>,
}

impl StatisticLayout {
    pub(super) fn format(&self, text: &str, values: [i64; 3]) -> Result<String> {
        let (prefix, suffix) = text
            .split_at_checked(self.split)
            .ok_or("Plantilla Fabric inválida")?;
        let mut output = String::from(prefix);
        let mut values = values.into_iter();
        for part in &self.format {
            match part {
                FormatPart::Text(text) => output.push_str(text),
                FormatPart::Number(width) => {
                    let value = values
                        .next()
                        .ok_or("Falta un entero de la plantilla Fabric")?;
                    write!(output, "{value:0width$}", width = *width)?;
                }
            }
        }
        output.push_str(suffix);
        Ok(output)
    }
}

impl StatisticBody {
    pub(super) fn layout(&self) -> StatisticLayout {
        StatisticLayout {
            len: self.text.len(),
            broadcast: self.broadcast,
            split: self.split,
            format: self.format.clone(),
        }
    }

    pub(super) fn emit(&self, builder: &mut FunctionBuilder<'_>, input: Value, payload: Value) {
        let input = builder
            .ins()
            .load(types::I32, MemFlagsData::new(), input, 0);
        let input = builder.ins().sextend(types::I64, input);
        let mut values = Vec::with_capacity(self.operations.len() + 1);
        values.push(input);
        for &operation in &self.operations {
            values.push(operation.emit(builder, |index| values[index]));
        }
        for (&index, offset) in self.outputs.iter().zip([0, 8, 16]) {
            builder
                .ins()
                .store(MemFlagsData::new(), values[index], payload, offset);
        }
        let result = builder.ins().iconst(types::I32, i64::from(self.result));
        builder.ins().return_(&[result]);
    }
}

fn format_parts(template: &str, count: usize) -> Option<Vec<FormatPart>> {
    if template.len() > 4096 {
        return None;
    }
    let mut parts = Vec::new();
    let mut remaining = template;
    let mut numbers = 0;
    while let Some((literal, rest)) = remaining.split_once('%') {
        if !literal.is_empty() {
            parts.push(FormatPart::Text(literal.to_owned()));
        }
        if let Some(rest) = rest.strip_prefix('%') {
            parts.push(FormatPart::Text("%".into()));
            remaining = rest;
            continue;
        }
        let (width, rest) = if let Some(tail) = rest.strip_prefix('0') {
            let digits = tail.find('d')?;
            let number = tail[..digits].parse::<usize>().ok()?;
            if !(1..=32).contains(&number)
                || !tail[..digits].bytes().all(|byte| byte.is_ascii_digit())
                || tail[..digits].starts_with('0')
            {
                return None;
            }
            (number, &tail[digits + 1..])
        } else {
            (0, rest.strip_prefix('d')?)
        };
        numbers += 1;
        parts.push(FormatPart::Number(width));
        remaining = rest;
    }
    if !remaining.is_empty() {
        parts.push(FormatPart::Text(remaining.to_owned()));
    }
    (numbers == count).then_some(parts)
}

pub(super) fn starts_with_player_read(body: &CodeData<'_>) -> bool {
    matches!(
        opcodes(body).get(3),
        Some((_, Opcode::Invokevirtual(player))) if call(
            player, SOURCE, "getPlayerOrException", "()Lnet/minecraft/server/level/ServerPlayer;"
        )
    )
}

pub(super) fn translate(
    class: &ClassFile<'_>,
    name: &str,
    body: &CodeData<'_>,
) -> Result<StatisticBody> {
    use Opcode::*;
    let invalid = || {
        format!(
            "{}.{name}: lectura de estadística o formato fuera del contrato",
            class.this_class
        )
    };
    let [
        (_, Aload(0)),
        (_, Invokevirtual(source)),
        (_, Checkcast(ObjectArrayType::BinaryName(cast))),
        (_, Invokevirtual(player)),
        (_, Astore(saved_player)),
        (_, Aload(read_player)),
        (_, Invokevirtual(stats)),
        (_, Getstatic(category)),
        (_, Getstatic(statistic)),
        (_, Invokevirtual(stat)),
        (_, Invokevirtual(get)),
        (_, Istore(input)),
        rest @ ..,
    ] = opcodes(body)
    else {
        return Err(invalid().into());
    };
    if *saved_player == 0
        || saved_player != read_player
        || *saved_player >= body.max_locals
        || *input == 0
        || *input >= body.max_locals
        || body.max_locals > 16
        || !call(
            source,
            BRIGADIER_CONTEXT,
            "getSource",
            "()Ljava/lang/Object;",
        )
        || cast != SOURCE
        || !call(
            player,
            SOURCE,
            "getPlayerOrException",
            "()Lnet/minecraft/server/level/ServerPlayer;",
        )
        || !call(
            stats,
            PLAYER,
            "getStats",
            "()Lnet/minecraft/stats/ServerStatsCounter;",
        )
        || !call(category, STATS, "CUSTOM", "Lnet/minecraft/stats/StatType;")
        || !crate::aot::bytecode::matches_member(
            statistic,
            STATS,
            "Lnet/minecraft/resources/Identifier;",
        )
        || !call(
            stat,
            "net/minecraft/stats/StatType",
            "get",
            "(Ljava/lang/Object;)Lnet/minecraft/stats/Stat;",
        )
        || !call(
            get,
            "net/minecraft/stats/ServerStatsCounter",
            "getValue",
            "(Lnet/minecraft/stats/Stat;)I",
        )
    {
        return Err(invalid().into());
    }
    let statistic = match statistic.name_and_type.name.as_ref() {
        "PLAY_TIME" => FabricStatistic::PlayTime,
        "TOTAL_WORLD_TIME" => FabricStatistic::TotalWorldTime,
        "DEATHS" => FabricStatistic::Deaths,
        "PLAYER_KILLS" => FabricStatistic::PlayerKills,
        "MOB_KILLS" => FabricStatistic::MobKills,
        other => {
            return Err(format!(
                "{}.{name}: estadística Minecraft {other} fuera del contrato",
                class.this_class
            )
            .into());
        }
    };

    let [
        expression @ ..,
        (_, Invokestatic(format)),
        (_, Astore(saved_text)),
        (_, Aload(0)),
        (_, Invokevirtual(send_source)),
        (_, Checkcast(ObjectArrayType::BinaryName(send_cast))),
        (_, Aload(read_text)),
        (_, Invokedynamic(supplier)),
        (_, broadcast),
        (_, Invokevirtual(send)),
        (_, result),
        (_, Ireturn),
    ] = rest
    else {
        return Err(invalid().into());
    };
    let broadcast = match broadcast {
        Iconst0 => false,
        Iconst1 => true,
        _ => return Err(invalid().into()),
    };
    let result = int_literal(result).ok_or_else(invalid)?;
    if *saved_text == 0
        || saved_text != read_text
        || *saved_text >= body.max_locals
        || !call(
            format,
            "java/lang/String",
            "format",
            "(Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/String;",
        )
        || !call(
            send_source,
            BRIGADIER_CONTEXT,
            "getSource",
            "()Ljava/lang/Object;",
        )
        || send_cast != SOURCE
        || !call(
            send,
            SOURCE,
            "sendSuccess",
            "(Ljava/util/function/Supplier;Z)V",
        )
    {
        return Err(invalid().into());
    }
    let format_start = expression
        .iter()
        .position(|(_, opcode)| string(opcode).is_some())
        .ok_or_else(invalid)?;
    let [
        (_, template),
        (_, count),
        (_, Anewarray(ObjectArrayType::BinaryName(element))),
        boxed @ ..,
    ] = &expression[format_start..]
    else {
        return Err(invalid().into());
    };
    let count = int_literal(count)
        .filter(|count| (1..=3).contains(count))
        .ok_or_else(invalid)? as usize;
    if element != "java/lang/Object" || boxed.len() != count * 5 || body.max_stack < 6 {
        return Err(invalid().into());
    }
    let format = format_parts(string(template).ok_or_else(invalid)?, count).ok_or_else(invalid)?;
    let numeric = &expression[..format_start];
    if numeric.iter().any(|(_, opcode)| match opcode {
        Iload(slot) | Lload(slot) => *slot >= body.max_locals,
        Lstore(slot) => *slot == 0 || slot.saturating_add(1) >= body.max_locals,
        _ => false,
    }) {
        return Err(invalid().into());
    }
    let mut operations = Vec::new();
    let mut translator = LongExpression::new(&[(usize::from(*input), Operand::WidenedInt(0))]);
    for instruction in numeric {
        translator
            .lower_with(std::slice::from_ref(instruction), |operation| {
                operations.push(operation);
                operations.len()
            })
            .map_err(|error| format!("{}.{name}: {error}", class.this_class))?;
        if translator.stack_slots() > usize::from(body.max_stack) {
            return Err(format!(
                "{}.{name}: bytecode @{}: max_stack excedido",
                class.this_class, instruction.0
            )
            .into());
        }
    }
    if !translator.stack_is_empty() {
        return Err(invalid().into());
    }
    let mut outputs = Vec::with_capacity(count);
    for (index, boxed) in boxed.as_chunks::<5>().0.iter().enumerate() {
        let [
            (_, Dup),
            (_, array_index),
            (_, Lload(slot)),
            (_, Invokestatic(box_long)),
            (_, Aastore),
        ] = boxed
        else {
            return Err(invalid().into());
        };
        if int_literal(array_index) != Some(index as i32)
            || !call(box_long, "java/lang/Long", "valueOf", "(J)Ljava/lang/Long;")
        {
            return Err(invalid().into());
        }
        outputs.push(translator.local_long(*slot).ok_or_else(invalid)?);
    }

    const HELPER: &str = "(Ljava/lang/String;)Lnet/minecraft/network/chat/Component;";
    let helper = lambda_contract(
        class,
        supplier,
        "get",
        "(Ljava/lang/String;)Ljava/util/function/Supplier;",
        [
            "()Ljava/lang/Object;",
            HELPER,
            "()Lnet/minecraft/network/chat/Component;",
        ],
    )
    .ok_or_else(invalid)?;
    let [
        (_, Aload(0)),
        (_, Invokedynamic(concat)),
        (_, Invokestatic(literal)),
        (_, Areturn),
    ] = opcodes(method(class, helper, HELPER, true, 1, 1)?)
    else {
        return Err(invalid().into());
    };
    if !call(
        literal,
        TEXT,
        "literal",
        "(Ljava/lang/String;)Lnet/minecraft/network/chat/MutableComponent;",
    ) {
        return Err(invalid().into());
    }
    let (prefix, suffix) = concat_template(class, concat, "(Ljava/lang/String;)Ljava/lang/String;")
        .ok_or_else(invalid)?;
    Ok(StatisticBody {
        statistic,
        text: format!("{prefix}{suffix}"),
        split: prefix.len(),
        format,
        operations,
        outputs,
        result,
        broadcast,
    })
}

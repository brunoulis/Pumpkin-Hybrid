use super::{
    BRIGADIER_CONTEXT, CommandNode, CommandStep, Instruction, MethodKind, SOURCE, call,
    concat_recipe, emit_text, lambda_contract, method, opcodes, string,
    text_argument::{PLAYER, PLAYERS, STRING_ARGUMENT, TEXT},
    verified_method,
};
use crate::{Result, aot::integer::int_literal};
use cafebabe::{
    ClassFile, MethodAccessFlags,
    attributes::CodeData,
    bytecode::Opcode,
    constant_pool::{MemberRef, ObjectArrayType},
};
use cranelift_codegen::ir::{InstBuilder, MemFlagsData, Value, condcodes::IntCC, types};
use cranelift_frontend::FunctionBuilder;
use cranelift_object::ObjectModule;

const ABILITIES: &str = "net/minecraft/world/entity/player/Abilities";
const CHANGE: &str =
    "(Lnet/minecraft/commands/CommandSourceStack;Lnet/minecraft/server/level/ServerPlayer;)I";
const LITERAL: &str = "(Ljava/lang/String;)Lnet/minecraft/network/chat/MutableComponent;";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FlightTarget {
    Source,
    Named(String),
}

#[derive(Debug, PartialEq, Eq)]
pub enum FlightEffect<'a> {
    Change {
        allow_flying: bool,
        message: String,
        result: i32,
        broadcast: bool,
    },
    Missing {
        message: &'a str,
        result: i32,
    },
}

pub(super) struct FlightBody {
    pub(super) target: FlightTarget,
    template: [String; 3],
    enabled: String,
    disabled: String,
    missing: Option<(String, i32)>,
    result: i32,
    broadcast: bool,
}

pub(super) struct FlightLayout {
    template: [String; 3],
    enabled: usize,
    disabled: usize,
    missing: Option<usize>,
    broadcast: bool,
}

impl FlightLayout {
    pub(super) fn label_len(&self, allow_flying: bool) -> usize {
        if allow_flying {
            self.enabled
        } else {
            self.disabled
        }
    }

    pub(super) fn missing_len(&self) -> Result<usize> {
        self.missing
            .ok_or_else(|| "Falta el jugador del comando Fabric".into())
    }

    pub(super) fn change(
        &self,
        name: &str,
        label: &str,
        allow_flying: bool,
        result: i32,
    ) -> FlightEffect<'_> {
        let [prefix, middle, suffix] = &self.template;
        FlightEffect::Change {
            allow_flying,
            message: format!("{prefix}{label}{middle}{name}{suffix}"),
            result,
            broadcast: self.broadcast,
        }
    }
}

impl FlightBody {
    pub(super) fn layout(&self) -> FlightLayout {
        FlightLayout {
            template: self.template.clone(),
            enabled: self.enabled.len(),
            disabled: self.disabled.len(),
            missing: self.missing.as_ref().map(|(message, _)| message.len()),
            broadcast: self.broadcast,
        }
    }

    pub(super) fn emit(
        &self,
        object: &mut ObjectModule,
        builder: &mut FunctionBuilder<'_>,
        index: usize,
        [input, output, payload]: [Value; 3],
    ) -> Result<()> {
        let current = builder
            .ins()
            .load(types::I32, MemFlagsData::new(), input, 0);
        if let Some((message, result)) = &self.missing {
            let missing = builder.create_block();
            let found = builder.create_block();
            let absent = builder.ins().icmp_imm_s(IntCC::Equal, current, -1);
            builder.ins().brif(absent, missing, &[], found, &[]);
            builder.switch_to_block(missing);
            emit_text(
                object,
                builder,
                &format!("flight_missing_{index}"),
                message,
                output,
            )?;
            let result = builder.ins().iconst(types::I32, i64::from(*result));
            builder.ins().return_(&[result]);
            builder.switch_to_block(found);
        }
        let next = builder.ins().icmp_imm_s(IntCC::Equal, current, 0);
        let value = builder.ins().uextend(types::I64, next);
        builder.ins().store(MemFlagsData::new(), value, payload, 0);
        let enabled = builder.create_block();
        let disabled = builder.create_block();
        let result = builder.ins().iconst(types::I32, i64::from(self.result));
        builder.ins().brif(next, enabled, &[], disabled, &[]);
        for (block, name, label) in [
            (enabled, "enabled", &self.enabled),
            (disabled, "disabled", &self.disabled),
        ] {
            builder.switch_to_block(block);
            emit_text(
                object,
                builder,
                &format!("flight_{name}_{index}"),
                label,
                output,
            )?;
            builder.ins().return_(&[result]);
        }
        Ok(())
    }
}

pub(super) fn translate(
    class: &ClassFile<'_>,
    name: &str,
    body: &CodeData<'_>,
    path: &[CommandStep],
) -> Result<Option<FlightBody>> {
    let Some((helper, target, missing)) = dispatch(class, body, path) else {
        return Ok(None);
    };
    let invalid = || {
        format!(
            "{}.{name}: método de capacidades de vuelo fuera del contrato",
            class.this_class
        )
    };
    // The callback uses invokevirtual on its captured receiver. A private target has no overrides.
    if !class.methods.iter().any(|method| {
        method.name == helper
            && method.descriptor.to_string() == CHANGE
            && method.access_flags.contains(MethodAccessFlags::PRIVATE)
    }) {
        return Err(invalid().into());
    }
    let body = verified_method(class, helper, CHANGE, MethodKind::Bound, 3, 5)?;
    let mut flight = changes_flight(class, body).ok_or_else(invalid)?;
    flight.target = target;
    flight.missing = missing;
    Ok(Some(flight))
}

type TargetDispatch<'a> = (&'a str, FlightTarget, Option<(String, i32)>);

fn dispatch<'a>(
    class: &ClassFile<'_>,
    body: &'a CodeData<'_>,
    path: &[CommandStep],
) -> Option<TargetDispatch<'a>> {
    use Opcode::*;
    let code = opcodes(body);
    if body.max_stack < 3 {
        return None;
    }
    if let [
        (_, Aload(0)),
        first @ ..,
        (_, Invokevirtual(player)),
        (_, Invokevirtual(helper)),
        (_, Ireturn),
    ] = code
        && first.len() == 6
        && path
            .iter()
            .all(|step| matches!(step.node, CommandNode::Literal(_)))
        && source(&first[..3], 1)
        && source(&first[3..], 1)
        && call(
            player,
            SOURCE,
            "getPlayerOrException",
            "()Lnet/minecraft/server/level/ServerPlayer;",
        )
        && same_class(class, helper)
    {
        return Some((&helper.name_and_type.name, FlightTarget::Source, None));
    }
    let mut named = path.iter().filter_map(|step| match &step.node {
        CommandNode::Text { name, .. } => Some(name),
        _ => None,
    });
    let name = named.next()?;
    if named.next().is_some() || body.max_locals < 4 {
        return None;
    }
    let [
        (_, Aload(1)),
        (_, argument),
        (_, Invokestatic(get_string)),
        (_, Astore(2)),
        source1 @ ..,
        (_, Invokevirtual(server)),
        (_, Invokevirtual(players)),
        (_, Aload(2)),
        (_, Invokevirtual(by_name)),
        (_, Astore(3)),
        (_, Aload(3)),
        (branch, Ifnull(if_missing)),
        (_, Aload(0)),
        (_, Aload(1)),
        (_, Invokevirtual(source2)),
        (_, Checkcast(ObjectArrayType::BinaryName(cast2))),
        (_, Aload(3)),
        (_, Invokevirtual(helper)),
        (_, Ireturn),
        (failure, Aload(1)),
        (_, Invokevirtual(source3)),
        (_, Checkcast(ObjectArrayType::BinaryName(cast3))),
        (_, message),
        (_, Invokestatic(literal)),
        (_, Invokevirtual(send_failure)),
        (_, result),
        (_, Ireturn),
    ] = code
    else {
        return None;
    };
    if string(argument)? != name
        || !call(
            get_string,
            STRING_ARGUMENT,
            "getString",
            "(Lcom/mojang/brigadier/context/CommandContext;Ljava/lang/String;)Ljava/lang/String;",
        )
        || !source(source1, 1)
        || !call(
            server,
            SOURCE,
            "getServer",
            "()Lnet/minecraft/server/MinecraftServer;",
        )
        || !call(
            players,
            "net/minecraft/server/MinecraftServer",
            "getPlayerList",
            "()Lnet/minecraft/server/players/PlayerList;",
        )
        || !call(
            by_name,
            PLAYERS,
            "getPlayerByName",
            "(Ljava/lang/String;)Lnet/minecraft/server/level/ServerPlayer;",
        )
        || !jumps(*branch, *if_missing, *failure)
        || !get_source(source2, cast2)
        || !get_source(source3, cast3)
        || !same_class(class, helper)
        || !call(literal, TEXT, "literal", LITERAL)
        || !call(
            send_failure,
            SOURCE,
            "sendFailure",
            "(Lnet/minecraft/network/chat/Component;)V",
        )
    {
        return None;
    }
    let message = string(message)?.to_owned();
    (message.len() <= 4096).then_some((
        &helper.name_and_type.name,
        FlightTarget::Named(name.clone()),
        Some((message, int_literal(result)?)),
    ))
}

fn source(code: &[Instruction<'_>], local: u16) -> bool {
    matches!(code, [(_, Opcode::Aload(slot)), (_, Opcode::Invokevirtual(source)), (_, Opcode::Checkcast(ObjectArrayType::BinaryName(cast)))] if *slot == local && get_source(source, cast))
}

fn get_source(member: &MemberRef<'_>, cast: &str) -> bool {
    cast == SOURCE
        && call(
            member,
            BRIGADIER_CONTEXT,
            "getSource",
            "()Ljava/lang/Object;",
        )
}

fn same_class(class: &ClassFile<'_>, member: &MemberRef<'_>) -> bool {
    !member.name_and_type.name.starts_with('<')
        && super::bytecode::matches_member(member, &class.this_class, CHANGE)
}

fn jumps(origin: usize, relative: i32, target: usize) -> bool {
    origin.checked_add_signed(relative as isize) == Some(target)
}

fn changes_flight(class: &ClassFile<'_>, body: &CodeData<'_>) -> Option<FlightBody> {
    use Opcode::*;
    let [
        (_, Aload(2)),
        (_, Invokevirtual(abilities1)),
        (_, Getfield(read_permission)),
        (test, Ifne(already)),
        (_, Iconst1),
        (enable, Goto(store_enabled)),
        (deny, Iconst0),
        (assign, Istore(3)),
        (_, Aload(2)),
        (_, Invokevirtual(abilities2)),
        (_, Iload(3)),
        (_, Putfield(write_permission)),
        (_, Iload(3)),
        (check, Ifne(skip_stop)),
        (_, Aload(2)),
        (_, Invokevirtual(abilities3)),
        (_, Iconst0),
        (_, Putfield(stop)),
        (notify, Aload(2)),
        (_, Invokevirtual(update)),
        (_, Iload(3)),
        (status, Ifeq(select_disabled)),
        (_, enabled),
        (chosen, Goto(join)),
        (disabled_offset, disabled),
        (player, Aload(2)),
        (_, Invokevirtual(name)),
        (_, Invokeinterface(get_string, 1)),
        (_, Invokedynamic(concat)),
        (_, Invokestatic(literal)),
        (_, Astore(4)),
        (_, Aload(1)),
        (_, Aload(4)),
        (_, Invokedynamic(supplier)),
        (_, broadcast),
        (_, Invokevirtual(success)),
        (_, result),
        (_, Ireturn),
    ] = opcodes(body)
    else {
        return None;
    };
    if !jumps(*test, *already, *deny)
        || !jumps(*enable, *store_enabled, *assign)
        || !jumps(*check, *skip_stop, *notify)
        || !jumps(*status, *select_disabled, *disabled_offset)
        || !jumps(*chosen, *join, *player)
        || ![abilities1, abilities2, abilities3].into_iter().all(|get| {
            call(
                get,
                PLAYER,
                "getAbilities",
                "()Lnet/minecraft/world/entity/player/Abilities;",
            )
        })
        || !call(read_permission, ABILITIES, "mayfly", "Z")
        || !call(write_permission, ABILITIES, "mayfly", "Z")
        || !call(stop, ABILITIES, "flying", "Z")
        || !call(update, PLAYER, "onUpdateAbilities", "()V")
        || !call(
            name,
            PLAYER,
            "getName",
            "()Lnet/minecraft/network/chat/Component;",
        )
        || !call(get_string, TEXT, "getString", "()Ljava/lang/String;")
        || !call(literal, TEXT, "literal", LITERAL)
        || !call(
            success,
            SOURCE,
            "sendSuccess",
            "(Ljava/util/function/Supplier;Z)V",
        )
    {
        return None;
    }
    const IDENTITY: &str =
        "(Lnet/minecraft/network/chat/Component;)Lnet/minecraft/network/chat/Component;";
    let identity = lambda_contract(
        class,
        supplier,
        "get",
        "(Lnet/minecraft/network/chat/Component;)Ljava/util/function/Supplier;",
        [
            "()Ljava/lang/Object;",
            IDENTITY,
            "()Lnet/minecraft/network/chat/Component;",
        ],
    )?;
    if !matches!(
        opcodes(method(class, identity, IDENTITY, true, 1, 1).ok()?),
        [(_, Aload(0)), (_, Areturn)]
    ) {
        return None;
    }
    let template = concat_recipe(
        class,
        concat,
        "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
    )?;
    let [prefix, middle, suffix]: [&str; 3] = template
        .split('\u{1}')
        .collect::<Vec<_>>()
        .try_into()
        .ok()?;
    let (enabled, disabled) = (string(enabled)?, string(disabled)?);
    if enabled.len() > 4096 || disabled.len() > 4096 {
        return None;
    }
    Some(FlightBody {
        target: FlightTarget::Source,
        template: [prefix, middle, suffix].map(str::to_owned),
        enabled: enabled.to_owned(),
        disabled: disabled.to_owned(),
        missing: None,
        result: int_literal(result)?,
        broadcast: match broadcast {
            Iconst0 => false,
            Iconst1 => true,
            _ => return None,
        },
    })
}

use super::{SOURCE, bytecode, call, lambda_contract};
use cafebabe::{ClassFile, MethodAccessFlags, bytecode::Opcode, constant_pool::InvokeDynamic};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandPermission {
    Level(u8),
    Operator { allow_non_player: bool },
}

pub(super) fn operator_predicate(
    class: &ClassFile<'_>,
    site: &InvokeDynamic<'_>,
) -> Option<CommandPermission> {
    const SIGNATURE: &str = "(Lnet/minecraft/commands/CommandSourceStack;)Z";
    let name = lambda_contract(
        class,
        site,
        "test",
        "()Ljava/util/function/Predicate;",
        ["(Ljava/lang/Object;)Z", SIGNATURE, SIGNATURE],
    )?;
    let mut methods = class
        .methods
        .iter()
        .filter(|method| method.name == name && method.descriptor.to_string() == SIGNATURE);
    let method = methods.next()?;
    if methods.next().is_some()
        || !method.access_flags.contains(MethodAccessFlags::STATIC)
        || method.access_flags.intersects(
            MethodAccessFlags::NATIVE
                | MethodAccessFlags::ABSTRACT
                | MethodAccessFlags::SYNCHRONIZED,
        )
    {
        return None;
    }
    let body = bytecode::unique_code_body(method).ok()?;
    use Opcode::*;
    let [
        (start, Aload(0)),
        (_, Invokevirtual(server)),
        (_, Invokevirtual(players)),
        (_, Aload(0)),
        (_, Invokevirtual(player)),
        (_, Invokevirtual(profile)),
        (_, Invokevirtual(operator)),
        (end, Ireturn),
        (fallback, Astore(slot)),
        (_, result),
        (_, Ireturn),
    ] = body.bytecode.as_ref()?.opcodes.as_slice()
    else {
        return None;
    };
    let [handler] = body.exception_table.as_slice() else {
        return None;
    };
    if body.max_stack < 2
        || *slot == 0
        || *slot >= body.max_locals
        || usize::from(handler.start_pc) != *start
        || usize::from(handler.end_pc) != *end
        || usize::from(handler.handler_pc) != *fallback
        || handler.catch_type.as_deref() != Some("java/lang/Exception")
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
            player,
            SOURCE,
            "getPlayerOrException",
            "()Lnet/minecraft/server/level/ServerPlayer;",
        )
        || !call(
            profile,
            "net/minecraft/server/level/ServerPlayer",
            "nameAndId",
            "()Lnet/minecraft/server/players/NameAndId;",
        )
        || !call(
            operator,
            "net/minecraft/server/players/PlayerList",
            "isOp",
            "(Lnet/minecraft/server/players/NameAndId;)Z",
        )
    {
        return None;
    }
    let allow_non_player = match result {
        Iconst0 => false,
        Iconst1 => true,
        _ => return None,
    };
    Some(CommandPermission::Operator { allow_non_player })
}

use super::{
    ARGUMENT_BUILDER, BRIGADIER_CONTEXT, COMMANDS, CommandNode, Instruction, SOURCE, bootstrap,
    call, lambda_contract, method, opcodes,
};
use cafebabe::{
    ClassFile,
    bytecode::Opcode,
    constant_pool::{BootstrapArgument, InvokeDynamic, ObjectArrayType, ReferenceKind},
};

pub(super) const STRING_ARGUMENT: &str = "com/mojang/brigadier/arguments/StringArgumentType";
pub(super) const PLAYERS: &str = "net/minecraft/server/players/PlayerList";
pub(super) const PLAYER: &str = "net/minecraft/server/level/ServerPlayer";
pub(super) const TEXT: &str = "net/minecraft/network/chat/Component";

pub(super) fn declaration<'a, 'bytes>(
    class: &ClassFile<'_>,
    name: &str,
    code: &'a [Instruction<'bytes>],
    stack: usize,
    depth: usize,
) -> Option<(CommandNode, &'a [Instruction<'bytes>])> {
    let [
        (_, Opcode::Invokestatic(string)),
        (_, Opcode::Invokestatic(argument)),
        rest @ ..,
    ] = code
    else {
        return None;
    };
    if stack < depth + 3
        || !call(
            string,
            STRING_ARGUMENT,
            "string",
            "()Lcom/mojang/brigadier/arguments/StringArgumentType;",
        )
        || !call(
            argument,
            COMMANDS,
            "argument",
            "(Ljava/lang/String;Lcom/mojang/brigadier/arguments/ArgumentType;)Lcom/mojang/brigadier/builder/RequiredArgumentBuilder;",
        )
    {
        return None;
    }
    let (suggest_players, rest) = match rest {
        [
            (_, Opcode::Invokedynamic(site)),
            (_, Opcode::Invokevirtual(suggests)),
            tail @ ..,
        ] if call(
            suggests,
            ARGUMENT_BUILDER,
            "suggests",
            "(Lcom/mojang/brigadier/suggestion/SuggestionProvider;)Lcom/mojang/brigadier/builder/RequiredArgumentBuilder;",
        ) =>
        {
            if !suggests_players(class, site) {
                return None;
            }
            (true, tail)
        }
        _ => (false, rest),
    };
    Some((
        CommandNode::Text {
            name: name.to_owned(),
            suggest_players,
        },
        rest,
    ))
}

fn suggests_players(class: &ClassFile<'_>, site: &InvokeDynamic<'_>) -> bool {
    const CALLBACK: &str = "(Lcom/mojang/brigadier/context/CommandContext;Lcom/mojang/brigadier/suggestion/SuggestionsBuilder;)Ljava/util/concurrent/CompletableFuture;";
    const STREAM: &str = "java/util/stream/Stream";
    let Some(name) = lambda_contract(
        class,
        site,
        "getSuggestions",
        "()Lcom/mojang/brigadier/suggestion/SuggestionProvider;",
        [CALLBACK; 3],
    ) else {
        return false;
    };
    let Ok(body) = method(class, name, CALLBACK, true, 2, 2) else {
        return false;
    };
    use Opcode::*;
    let [
        (_, Aload(0)),
        (_, Invokevirtual(source)),
        (_, Checkcast(ObjectArrayType::BinaryName(cast))),
        (_, Invokevirtual(server)),
        (_, Invokevirtual(players)),
        (_, Invokevirtual(list)),
        (_, Invokeinterface(stream, 1)),
        (_, Invokedynamic(name)),
        (_, Invokeinterface(map_name, 2)),
        (_, Invokedynamic(text)),
        (_, Invokeinterface(map_text, 2)),
        (_, Invokestatic(to_list)),
        (_, Invokeinterface(collect, 2)),
        (_, Checkcast(ObjectArrayType::BinaryName(iterable))),
        (_, Aload(1)),
        (_, Invokestatic(suggest)),
        (_, Areturn),
    ] = opcodes(body)
    else {
        return false;
    };
    cast == SOURCE
        && iterable == "java/lang/Iterable"
        && call(
            source,
            BRIGADIER_CONTEXT,
            "getSource",
            "()Ljava/lang/Object;",
        )
        && call(
            server,
            SOURCE,
            "getServer",
            "()Lnet/minecraft/server/MinecraftServer;",
        )
        && call(
            players,
            "net/minecraft/server/MinecraftServer",
            "getPlayerList",
            "()Lnet/minecraft/server/players/PlayerList;",
        )
        && call(list, PLAYERS, "getPlayers", "()Ljava/util/List;")
        && call(
            stream,
            "java/util/List",
            "stream",
            "()Ljava/util/stream/Stream;",
        )
        && [map_name, map_text].into_iter().all(|map| {
            call(
                map,
                STREAM,
                "map",
                "(Ljava/util/function/Function;)Ljava/util/stream/Stream;",
            )
        })
        && maps(
            class,
            name,
            ReferenceKind::InvokeVirtual,
            "net/minecraft/world/entity/player/Player",
            "getName",
            "()Lnet/minecraft/network/chat/Component;",
            "(Lnet/minecraft/server/level/ServerPlayer;)Lnet/minecraft/network/chat/Component;",
        )
        && maps(
            class,
            text,
            ReferenceKind::InvokeInterface,
            TEXT,
            "getString",
            "()Ljava/lang/String;",
            "(Lnet/minecraft/network/chat/Component;)Ljava/lang/String;",
        )
        && call(
            to_list,
            "java/util/stream/Collectors",
            "toList",
            "()Ljava/util/stream/Collector;",
        )
        && call(
            collect,
            STREAM,
            "collect",
            "(Ljava/util/stream/Collector;)Ljava/lang/Object;",
        )
        && call(
            suggest,
            "net/minecraft/commands/SharedSuggestionProvider",
            "suggest",
            "(Ljava/lang/Iterable;Lcom/mojang/brigadier/suggestion/SuggestionsBuilder;)Ljava/util/concurrent/CompletableFuture;",
        )
}

fn maps(
    class: &ClassFile<'_>,
    site: &InvokeDynamic<'_>,
    kind: ReferenceKind,
    owner: &str,
    name: &str,
    signature: &str,
    concrete: &str,
) -> bool {
    let Some(bootstrap) = bootstrap(class, site) else {
        return false;
    };
    let [
        BootstrapArgument::MethodType(erased),
        BootstrapArgument::MethodHandle(target),
        BootstrapArgument::MethodType(instance),
    ] = bootstrap.arguments.as_slice()
    else {
        return false;
    };
    let handle = &bootstrap.method;
    site.name_and_type.name == "apply"
        && site.name_and_type.descriptor == "()Ljava/util/function/Function;"
        && handle.kind == ReferenceKind::InvokeStatic
        && handle.class_name == "java/lang/invoke/LambdaMetafactory"
        && handle.member_ref.name == "metafactory"
        && handle.member_ref.descriptor == super::LAMBDA_SIGNATURE
        && erased == "(Ljava/lang/Object;)Ljava/lang/Object;"
        && instance == concrete
        && target.kind == kind
        && target.class_name == owner
        && target.member_ref.name == name
        && target.member_ref.descriptor == signature
}

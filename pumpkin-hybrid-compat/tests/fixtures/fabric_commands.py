"""Build Fabric 26.3 command fixtures against the real Java API."""

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path
from zipfile import ZipFile


def main(bundle, loader, api, output):
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        libraries = [loader]
        for archive, prefixes in [
            (bundle, ("server-26.3.jar", "brigadier-1.3.11.jar", "jspecify-", "datafixerupper-", "fastutil-")),
            (api, ("fabric-api-base-", "fabric-command-api-v2-")),
        ]:
            with ZipFile(archive) as jar:
                for prefix in prefixes:
                    entry, = (name for name in jar.namelist()
                              if Path(name).name.startswith(prefix) and name.endswith(".jar"))
                    path = root / Path(entry).name
                    path.write_bytes(jar.read(entry))
                    libraries.append(path)
        classpath = os.pathsep.join(map(str, libraries))
        for module, cls, entry, method, kind, command, text, result, extra in [
            ("seedling", "Atlas", "main", "onInitialize", "ModInitializer",
             "atlasnote", "Coordinates-ready", 7, ""),
            ("caldera", "Summit", "server", "onInitializeServer", "DedicatedServerModInitializer",
             "summitnote", "Summit-online", 2, ""),
            ("echo_collision", "Echo", "main", "onInitialize", "ModInitializer",
             "bundleecho", "Already registered", 3, ""),
            ("rejected", "Atlas", "main", "onInitialize", "ModInitializer",
             "atlasnote", "Coordinates-ready", 7, 'System.out.println("extra effect");'),
            ("arithmetic", "Counter", "main", "onInitialize", "ModInitializer",
             "scalevalue", "Total=", 0, ""),
            ("bad_argument", "Counter", "main", "onInitialize", "ModInitializer",
             "scalevalue", "Total=", 0, ""),
            ("world_write", "Placement", "main", "onInitialize", "ModInitializer",
             "paintblock", "", 0, ""),
            ("wrong_update", "Placement", "main", "onInitialize", "ModInitializer",
             "paintblock", "", 0, ""),
            ("world_read", "Observation", "main", "onInitialize", "ModInitializer",
             "checkgold", "", 0, ""),
            ("wrong_predicate", "Observation", "main", "onInitialize", "ModInitializer",
             "checkgold", "", 0, ""),
            ("world_replace", "Replacement", "main", "onInitialize", "ModInitializer",
             "gildstone", "", 0, ""),
            ("wrong_replace", "Replacement", "main", "onInitialize", "ModInitializer",
             "gildstone", "", 0, ""),
            ("world_columns", "Columns", "main", "onInitialize", "ModInitializer",
             "gildcolumn", "", 0, ""),
            ("duplicate_arguments", "Columns", "main", "onInitialize", "ModInitializer",
             "gildcolumn", "", 0, ""),
            ("maximum_arity", "Arguments", "main", "onInitialize", "ModInitializer",
             "maxarity", "", 0, ""),
            ("excess_arity", "Arguments", "main", "onInitialize", "ModInitializer",
             "excessarity", "", 0, ""),
        ]:
            builder = f'Commands.literal("{command}").executes(ctx -> {{'
            body = f'ctx.getSource().sendSystemMessage(Component.literal("{text}")); {extra} return {result};'
            if module in {"arithmetic", "bad_argument"}:
                name = "amount" if module == "arithmetic" else "other"
                builder = f'''Commands.literal("{command}").then(
                    Commands.argument("amount", IntegerArgumentType.integer(-2147483648, 40)).executes(ctx -> {{'''
                body = f'''int amount = IntegerArgumentType.getInteger(ctx, "{name}");
                    int total = amount * 3 + 2;
                    ctx.getSource().sendSystemMessage(Component.literal("{text}" + total + " points"));
                    return total;
                }}))'''
            elif module in {"world_write", "wrong_update"}:
                builder = f'''Commands.literal("{command}")
                    .requires(Commands.hasPermission(Commands.LEVEL_GAMEMASTERS))
                    .then(Commands.argument("height", IntegerArgumentType.integer(140, 155))
                    .executes(ctx -> {{'''
                placement = "setBlockAndUpdate" if module == "world_write" else "setBlock"
                flag = "" if module == "world_write" else ", 0"
                body = f'''return ctx.getSource().getLevel().{placement}(
                    new BlockPos(8, IntegerArgumentType.getInteger(ctx, "height"), 8),
                    Blocks.GOLD_BLOCK.defaultBlockState(){flag}
                ) ? 1 : 0; }}))'''
            elif module in {"world_read", "wrong_predicate"}:
                builder = f'''Commands.literal("{command}")
                    .then(Commands.argument("height", IntegerArgumentType.integer(140, 155))
                    .executes(ctx -> {{'''
                predicate = ".is(Blocks.GOLD_BLOCK)" if module == "world_read" else ".isAir()"
                body = f'''if (ctx.getSource().getLevel().getBlockState(
                    new BlockPos(8, IntegerArgumentType.getInteger(ctx, "height"), 8)
                ){predicate}) {{
                    ctx.getSource().sendSystemMessage(Component.literal("Gold-present"));
                    return 4;
                }}
                ctx.getSource().sendSystemMessage(Component.literal("Gold-absent"));
                return -2; }}))'''
            elif module in {"world_replace", "wrong_replace"}:
                builder = f'''Commands.literal("{command}")
                    .requires(Commands.hasPermission(Commands.LEVEL_GAMEMASTERS))
                    .then(Commands.argument("height", IntegerArgumentType.integer(140, 155))
                    .executes(ctx -> {{'''
                destination = "pos" if module == "world_replace" else "pos.above()"
                body = f'''var level = ctx.getSource().getLevel();
                    var pos = new BlockPos(8, IntegerArgumentType.getInteger(ctx, "height"), 8);
                    if (level.getBlockState(pos).is(Blocks.STONE)) {{
                        return level.setBlockAndUpdate({destination}, Blocks.GOLD_BLOCK.defaultBlockState()) ? 1 : 0;
                    }}
                    return 0;
                }}))'''
            elif module in {"world_columns", "duplicate_arguments"}:
                column = "column" if module == "world_columns" else "height"
                builder = f'''Commands.literal("{command}")
                    .requires(Commands.hasPermission(Commands.LEVEL_GAMEMASTERS))
                    .then(Commands.argument("height", IntegerArgumentType.integer(140, 155))
                    .then(Commands.argument("{column}", IntegerArgumentType.integer(7, 10))
                    .executes(ctx -> {{'''
                body = f'''var level = ctx.getSource().getLevel();
                    var pos = new BlockPos(IntegerArgumentType.getInteger(ctx, "{column}"),
                        IntegerArgumentType.getInteger(ctx, "height"), 8);
                    if (level.getBlockState(pos).is(Blocks.STONE)) {{
                        return level.setBlockAndUpdate(pos, Blocks.GOLD_BLOCK.defaultBlockState()) ? 1 : 0;
                    }}
                    return 0;
                }})))'''
            elif module in {"maximum_arity", "excess_arity"}:
                arity = 16 if module == "maximum_arity" else 17
                builder = f'Commands.literal("{command}")' + "".join(
                    f'.then(Commands.argument("value{i}", IntegerArgumentType.integer())'
                    for i in range(arity)
                ) + ".executes(ctx -> {"
                body = '''ctx.getSource().sendSystemMessage(Component.literal("Arguments accepted"));
                    return IntegerArgumentType.getInteger(ctx, "value15")
                        - IntegerArgumentType.getInteger(ctx, "value0");
                }''' + ")" * (arity + 1)
            else:
                body += "})"
            source = root / f"{cls}.java"
            source.write_text(f"""
package {module};
import com.mojang.brigadier.arguments.IntegerArgumentType;
import net.fabricmc.api.{kind};
import net.fabricmc.fabric.api.command.v2.CommandRegistrationCallback;
import net.minecraft.commands.Commands;
import net.minecraft.core.BlockPos;
import net.minecraft.network.chat.Component;
import net.minecraft.world.level.block.Blocks;

public final class {cls} implements {kind} {{
    public void {method}() {{
        CommandRegistrationCallback.EVENT.register((dispatcher, registry, environment) ->
            dispatcher.register({builder} {body}));
    }}
}}
""", encoding="utf-8")
            subprocess.run(["javac", "--release", "25", "-g:none", "-encoding", "UTF-8",
                            "-classpath", classpath, "-d", root, source], check=True)
            klass = f"{module}/{cls}.class"
            with ZipFile(output / f"{module}.jar", "w") as jar:
                jar.write(root / klass, klass)
                jar.writestr("fabric.mod.json", json.dumps({
                    "schemaVersion": 1, "id": module, "version": "1.0", "environment": "server",
                    "entrypoints": {entry: [f"{module}.{cls}"]},
                    "depends": {"minecraft": "26.3", "fabricloader": ">=0.20.1",
                                "fabric-command-api-v2": "*"},
                }))

        for module, second, side_effect in (
            ("command_bundle", "bundleplace", ""),
            ("duplicate_commands", "bundleping", ""),
            ("effectful_commands", "bundleplace", 'System.out.println("extra effect");'),
            ("vanilla_collision", "help", ""),
            ("tree_collision", "branchtree", ""),
        ):
            source = root / "Bundle.java"
            source.write_text(f"""
package {module};
import com.mojang.brigadier.arguments.IntegerArgumentType;
import net.fabricmc.api.ModInitializer;
import net.fabricmc.fabric.api.command.v2.CommandRegistrationCallback;
import net.minecraft.commands.Commands;
import net.minecraft.core.BlockPos;
import net.minecraft.network.chat.Component;
import net.minecraft.world.level.block.Blocks;

public final class Bundle implements ModInitializer {{
    public void onInitialize() {{
        CommandRegistrationCallback.EVENT.register((dispatcher, registry, environment) -> {{
            dispatcher.register(Commands.literal("bundleping").executes(ctx -> {{
                ctx.getSource().sendSystemMessage(Component.literal("Bundle-online"));
                return 11;
            }}));
            {side_effect}
            dispatcher.register(Commands.literal("{second}")
                .requires(Commands.hasPermission(Commands.LEVEL_GAMEMASTERS))
                .then(Commands.argument("height", IntegerArgumentType.integer(140, 155))
                    .executes(ctx -> ctx.getSource().getLevel().setBlockAndUpdate(
                        new BlockPos(8, IntegerArgumentType.getInteger(ctx, "height"), 8),
                        Blocks.EMERALD_BLOCK.defaultBlockState()) ? 1 : 0)));
        }});
        CommandRegistrationCallback.EVENT.register((dispatcher, registry, environment) ->
            dispatcher.register(Commands.literal("bundleecho")
                .then(Commands.argument("value", IntegerArgumentType.integer()).executes(ctx -> {{
                    int value = IntegerArgumentType.getInteger(ctx, "value");
                    ctx.getSource().sendSystemMessage(Component.literal("Bundle=" + value));
                    return value;
                }}))));
    }}
}}
""", encoding="utf-8")
            subprocess.run(["javac", "--release", "25", "-g:none", "-encoding", "UTF-8",
                            "-classpath", classpath, "-d", root, source], check=True)
            klass = f"{module}/Bundle.class"
            with ZipFile(output / f"{module}.jar", "w") as jar:
                jar.write(root / klass, klass)
                jar.writestr("fabric.mod.json", json.dumps({
                    "schemaVersion": 1, "id": module, "version": "1.0", "environment": "server",
                    "entrypoints": {"main": [f"{module}.Bundle"]},
                    "depends": {"minecraft": "26.3", "fabricloader": ">=0.20.1",
                                "fabric-command-api-v2": "*"},
                }))


        for module, last in (
            ("command_tree", ""),
            ("duplicate_siblings", '.then(Commands.literal("info").executes(ctx -> 0))'),
            ("duplicate_callback", '.executes(ctx -> 0)'),
            ("dead_branch", '.then(Commands.literal("unused"))'),
            ("sibling_arguments", '.then(Commands.argument("one", IntegerArgumentType.integer())'
             '.executes(ctx -> 0)).then(Commands.argument("two", IntegerArgumentType.integer())'
             '.executes(ctx -> 0))'),
            ("foreign_argument", '.then(Commands.literal("foreign").executes(ctx -> {'
             'int inner = IntegerArgumentType.getInteger(ctx, "inner");'
             'ctx.getSource().sendSystemMessage(Component.literal("Foreign=" + inner));'
             'return inner; }))'),
        ):
            source = root / "Tree.java"
            source.write_text(f"""
package {module};
import com.mojang.brigadier.arguments.IntegerArgumentType;
import net.fabricmc.api.ModInitializer;
import net.fabricmc.fabric.api.command.v2.CommandRegistrationCallback;
import net.minecraft.commands.Commands;
import net.minecraft.core.BlockPos;
import net.minecraft.network.chat.Component;
import net.minecraft.world.level.block.Blocks;

public final class Tree implements ModInitializer {{
    public void onInitialize() {{
        CommandRegistrationCallback.EVENT.register((dispatcher, registry, environment) ->
            dispatcher.register(Commands.literal("branchtree")
                .executes(ctx -> {{
                    ctx.getSource().sendSystemMessage(Component.literal("Tree-ready"));
                    return 17;
                }})
                .then(Commands.literal("info").executes(ctx -> {{
                    ctx.getSource().sendSystemMessage(Component.literal("Tree-info"));
                    return 4;
                }}))
                .then(Commands.literal("calc")
                    .then(Commands.argument("outer", IntegerArgumentType.integer(-20, 20))
                        .executes(ctx -> {{
                            int outer = IntegerArgumentType.getInteger(ctx, "outer");
                            ctx.getSource().sendSystemMessage(Component.literal("Outer=" + outer));
                            return outer;
                        }})
                        .then(Commands.argument("inner", IntegerArgumentType.integer(1, 10))
                            .executes(ctx -> {{
                                int outer = IntegerArgumentType.getInteger(ctx, "outer");
                                int inner = IntegerArgumentType.getInteger(ctx, "inner");
                                int total = outer * 10 + inner;
                                ctx.getSource().sendSystemMessage(Component.literal("Tree=" + total));
                                return total;
                            }}))))
                .then(Commands.literal("place")
                    .requires(Commands.hasPermission(Commands.LEVEL_GAMEMASTERS))
                    .then(Commands.argument("height", IntegerArgumentType.integer(140, 155))
                        .executes(ctx -> ctx.getSource().getLevel().setBlockAndUpdate(
                            new BlockPos(8, IntegerArgumentType.getInteger(ctx, "height"), 8),
                            Blocks.EMERALD_BLOCK.defaultBlockState()) ? 1 : 0)))
                {last}));
    }}
}}
""", encoding="utf-8")
            subprocess.run(["javac", "--release", "25", "-g:none", "-encoding", "UTF-8",
                            "-classpath", classpath, "-d", root, source], check=True)
            klass = f"{module}/Tree.class"
            with ZipFile(output / f"{module}.jar", "w") as jar:
                jar.write(root / klass, klass)
                jar.writestr("fabric.mod.json", json.dumps({
                    "schemaVersion": 1, "id": module, "version": "1.0", "environment": "server",
                    "entrypoints": {"main": [f"{module}.Tree"]},
                    "depends": {"minecraft": "26.3", "fabricloader": ">=0.20.1",
                                "fabric-command-api-v2": "*"},
                }))


        classes = {}
        for cls, base, callback, command, result in [
            ("Common", "ModInitializer", "onInitialize", "commonentry", 21),
            ("CommonExtra", "ModInitializer", "onInitialize", "extraentry", 22),
            ("Dedicated", "DedicatedServerModInitializer", "onInitializeServer", "dedicatedentry", 23),
            ("Duplicate", "DedicatedServerModInitializer", "onInitializeServer", "commonentry", 24),
        ]:
            source = root / f"{cls}.java"
            source.write_text(f"""
package split;
import net.fabricmc.api.{base};
import net.fabricmc.fabric.api.command.v2.CommandRegistrationCallback;
import net.minecraft.commands.Commands;
import net.minecraft.network.chat.Component;

public final class {cls} implements {base} {{
    public void {callback}() {{
        CommandRegistrationCallback.EVENT.register((dispatcher, registry, environment) ->
            dispatcher.register(Commands.literal("{command}").executes(ctx -> {{
                ctx.getSource().sendSystemMessage(Component.literal("Entry:{cls}"));
                return {result};
            }})));
    }}
}}
""", encoding="utf-8")
            subprocess.run(["javac", "--release", "25", "-g:none", "-encoding", "UTF-8",
                            "-classpath", classpath, "-d", root, source], check=True)
            classes[cls] = root / f"split/{cls}.class"
        source = root / "Client.java"
        source.write_text("""
package split;
import net.fabricmc.api.ClientModInitializer;
public final class Client implements ClientModInitializer {
    public void onInitializeClient() {
        System.out.println("Client entrypoint invoked");
    }
}
""", encoding="utf-8")
        subprocess.run(["javac", "--release", "25", "-g:none", "-encoding", "UTF-8",
                        "-classpath", classpath, "-d", root, source], check=True)
        classes["Client"] = root / "split/Client.class"
        for module, dedicated, extra_phase, mixins in [
            ("split_entries", "Dedicated", {}, [{"config": "client.mixins.json", "environment": "client"}]),
            ("split_duplicate", "Duplicate", {}, []),
            ("split_bad_class", "Client", {}, []),
            ("split_unknown", "Dedicated", {"custom": ["split.Client"]}, []),
            ("split_server_mixin", "Dedicated", {}, [{"config": "server.mixins.json", "environment": "server"}]),
        ]:
            with ZipFile(output / f"{module}.jar", "w") as jar:
                for cls, path in classes.items():
                    jar.write(path, f"split/{cls}.class")
                jar.writestr("client.mixins.json", '{"required":true,"package":"split","client":[]}')
                jar.writestr("server.mixins.json", '{"required":true,"package":"split","server":["Plugin"]}')
                jar.writestr("fabric.mod.json", json.dumps({
                    "schemaVersion": 1, "id": module, "version": "1.0",
                    "entrypoints": {"main": ["split.Common", "split.CommonExtra"],
                                    "client": ["split.Client"], "server": [f"split.{dedicated}"],
                                    **extra_phase},
                    "mixins": mixins,
                    "depends": {"minecraft": "26.3", "fabricloader": ">=0.20.1",
                                "fabric-command-api-v2": "*"},
                }))


        companion = root / "Companion.java"
        companion.write_text("""
package bound;
import com.mojang.brigadier.CommandDispatcher;
import net.minecraft.commands.CommandSourceStack;
import net.minecraft.commands.Commands;
import net.minecraft.network.chat.Component;
public final class Companion {
    public static void register(CommandDispatcher<CommandSourceStack> dispatcher) {
        dispatcher.register(Commands.literal("forwardinfo").executes(ctx -> {
            ctx.getSource().sendSystemMessage(Component.literal("Forwarded"));
            return 7;
        }));
    }
}
""", encoding="utf-8")
        subprocess.run(["javac", "--release", "25", "-g:none", "-encoding", "UTF-8",
                        "-classpath", classpath, "-d", root, companion], check=True)
        direct = """
        dispatcher.register(Commands.literal("boundvalue")
            .then(Commands.argument("value", IntegerArgumentType.integer(-20, 20))
                .executes(this::run)));
"""
        feedback = 'ctx.getSource().sendSystemMessage(Component.literal("Bound=" + (value * 2)));'
        for module, registration, relay, body in [
            ("bound_commands", direct, direct, feedback),
            ("receiver_command", direct, direct,
             'ctx.getSource().sendSystemMessage(Component.literal(this.message()));'),
            ("forwarded_commands", "forward(dispatcher, registry, side);", direct, feedback),
            ("foreign_dispatcher", "relay(new CommandDispatcher<>());", direct, feedback),
            ("forward_cycle", "relay(dispatcher);", "relay(dispatcher);", feedback),
        ]:
            source = root / "Bound.java"
            source.write_text(f"""
package bound;
import com.mojang.brigadier.CommandDispatcher;
import com.mojang.brigadier.arguments.IntegerArgumentType;
import com.mojang.brigadier.context.CommandContext;
import net.fabricmc.api.DedicatedServerModInitializer;
import net.fabricmc.fabric.api.command.v2.CommandRegistrationCallback;
import net.minecraft.commands.CommandBuildContext;
import net.minecraft.commands.CommandSourceStack;
import net.minecraft.commands.Commands;
import net.minecraft.network.chat.Component;

public final class Bound implements DedicatedServerModInitializer {{
    public void onInitializeServer() {{
        CommandRegistrationCallback.EVENT.register(this::register);
    }}

    private void register(CommandDispatcher<CommandSourceStack> dispatcher,
                          CommandBuildContext registry, Commands.CommandSelection side) {{
        {registration}
    }}

    private void forward(CommandDispatcher<CommandSourceStack> dispatcher,
                         CommandBuildContext registry, Commands.CommandSelection side) {{
        Companion.register(dispatcher);
        relay(dispatcher);
    }}

    private void relay(CommandDispatcher<CommandSourceStack> dispatcher) {{
        {relay}
    }}

    private int run(CommandContext<CommandSourceStack> ctx) {{
        int value = IntegerArgumentType.getInteger(ctx, "value");
        {body}
        return value + 4;
    }}

    private String message() {{
        return "Receiver used";
    }}
}}
""", encoding="utf-8")
            subprocess.run(["javac", "--release", "25", "-g:none", "-encoding", "UTF-8",
                            "-classpath", classpath + os.pathsep + str(root),
                            "-d", root, source], check=True)
            with ZipFile(output / f"{module}.jar", "w") as jar:
                jar.write(root / "bound/Bound.class", "bound/Bound.class")
                jar.write(root / "bound/Companion.class", "bound/Companion.class")
                jar.writestr("fabric.mod.json", json.dumps({
                    "schemaVersion": 1, "id": module, "version": "1.0",
                    "entrypoints": {"server": ["bound.Bound"]},
                    "depends": {"minecraft": "26.3", "fabricloader": ">=0.20.1",
                                "fabric-command-api-v2": "*"},
                }))

        for module, negate, fallback in [
            ("operator_guard", "", "true"),
            ("operator_deny_console", "", "false"),
            ("operator_inverted", "!", "true"),
        ]:
            source = root / "Guard.java"
            source.write_text(f"""
package guard;
import net.fabricmc.api.ModInitializer;
import net.fabricmc.fabric.api.command.v2.CommandRegistrationCallback;
import net.minecraft.commands.CommandSourceStack;
import net.minecraft.commands.Commands;
import net.minecraft.network.chat.Component;

public final class Guard implements ModInitializer {{
    public void onInitialize() {{
        CommandRegistrationCallback.EVENT.register((dispatcher, registry, side) ->
            dispatcher.register(Commands.literal("operatoronly").requires(Guard::allows)
                .executes(ctx -> {{
                    ctx.getSource().sendSystemMessage(Component.literal("Operator accepted"));
                    return 11;
                }})));
    }}

    private static boolean allows(CommandSourceStack source) {{
        try {{
            return {negate}source.getServer().getPlayerList().isOp(source.getPlayerOrException().nameAndId());
        }} catch (Exception error) {{
            return {fallback};
        }}
    }}
}}
""", encoding="utf-8")
            subprocess.run(["javac", "--release", "25", "-g:none", "-encoding", "UTF-8",
                            "-classpath", classpath, "-d", root, source], check=True)
            with ZipFile(output / f"{module}.jar", "w") as jar:
                jar.write(root / "guard/Guard.class", "guard/Guard.class")
                jar.writestr("fabric.mod.json", json.dumps({
                    "schemaVersion": 1, "id": module, "version": "1.0",
                    "entrypoints": {"main": ["guard.Guard"]},
                    "depends": {"minecraft": "26.3", "fabricloader": ">=0.20.1",
                                "fabric-command-api-v2": "*"},
                }))

        for module, extra in [
            ("hybrid_dimension", None),
            ("hybrid_unknown_data", "data/split/recipe/unknown.json"),
        ]:
            with ZipFile(output / f"{module}.jar", "w") as jar:
                jar.write(classes["Common"], "split/Common.class")
                jar.writestr("fabric.mod.json", json.dumps({
                    "schemaVersion": 1, "id": module, "version": "1.0",
                    "entrypoints": {"main": ["split.Common"]},
                    "depends": {"minecraft": "26.3", "fabricloader": ">=0.20.1",
                                "fabric-command-api-v2": "*"},
                }))
                jar.writestr("pack.mcmeta", json.dumps({
                    "pack": {"min_format": [121, 0], "max_format": [121, 0],
                             "description": "Combined Fabric command and dimension"},
                    "overlays": {"entries": [{"directory": "v26",
                                             "min_format": [121, 0], "max_format": [121, 0]}]},
                }))
                dimension = {
                    "type": "split:cavern",
                    "generator": {"type": "minecraft:flat", "settings": {
                        "biome": "minecraft:plains",
                        "layers": [{"block": "minecraft:bedrock", "height": 1},
                                   {"block": "minecraft:amethyst_block", "height": 4}],
                        "structure_overrides": [], "lakes": False, "features": False,
                    }},
                }
                dimension["generator"]["settings"]["layers"][1]["block"] = "minecraft:gold_block"
                jar.writestr("data/split/dimension/cavern.json", json.dumps(dimension))
                dimension["generator"]["settings"]["layers"][1]["block"] = "minecraft:amethyst_block"
                jar.writestr("v26/data/split/dimension/cavern.json", json.dumps(dimension))
                jar.writestr("data/split/dimension_type/cavern.json", json.dumps({
                    "min_y": 0, "height": 256, "logical_height": 256, "coordinate_scale": 1,
                    "has_skylight": True, "has_ceiling": False, "has_ender_dragon_fight": False,
                    "ambient_light": 0, "infiniburn": "#minecraft:infiniburn_overworld",
                    "monster_spawn_light_level": 0, "monster_spawn_block_light_limit": 0,
                    "skybox": "overworld",
                    "default_clock": "minecraft:overworld",
                }))
                if extra:
                    jar.writestr(extra, "{}")


        for module, body, static_init in [
            ("delegated_commands", "commands();", ""),
            ("delegated_effects", 'commands(); System.out.println("side effect");', ""),
            ("delegated_cycle", "install();", ""),
            ("delegated_clinit", "commands();", 'static { System.out.println("init"); }'),
            ("delegated_missing", "commands();", ""),
        ]:
            main_source = root / "Entry.java"
            helper_source = root / "Registrar.java"
            main_source.write_text(f"""
package delegated;
import net.fabricmc.api.ModInitializer;

public final class Entry implements ModInitializer {{
    public void onInitialize() {{ start(); }}
    private static void start() {{ shared.Registrar.install(); }}
}}
""", encoding="utf-8")
            helper_source.write_text(f"""
package shared;
import net.fabricmc.fabric.api.command.v2.CommandRegistrationCallback;
import net.minecraft.commands.Commands;
import net.minecraft.network.chat.Component;

public final class Registrar {{
    {static_init}
    public static void install() {{
        {body}
    }}
    private static void commands() {{
        CommandRegistrationCallback.EVENT.register((dispatcher, registry, environment) ->
            dispatcher.register(Commands.literal("delegatedinfo").executes(ctx -> {{
                ctx.getSource().sendSystemMessage(Component.literal("Helper ready"));
                return 29;
            }})));
    }}
}}
""", encoding="utf-8")
            subprocess.run(["javac", "--release", "25", "-g:none", "-encoding", "UTF-8",
                            "-classpath", classpath, "-d", root, main_source, helper_source],
                           check=True)
            with ZipFile(output / f"{module}.jar", "w") as jar:
                jar.write(root / "delegated/Entry.class", "delegated/Entry.class")
                if module != "delegated_missing":
                    jar.write(root / "shared/Registrar.class", "shared/Registrar.class")
                jar.writestr("fabric.mod.json", json.dumps({
                    "schemaVersion": 1, "id": module, "version": "1.0",
                    "entrypoints": {"main": ["delegated.Entry"]},
                    "depends": {"minecraft": "26.3", "fabricloader": ">=0.20.1",
                                "fabric-command-api-v2": "*"},
                }))


if __name__ == "__main__":
    main(*map(Path, sys.argv[1:]))

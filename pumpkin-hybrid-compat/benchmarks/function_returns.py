"""Compare return-run behavior in a disposable Fabric and Pumpkin world."""

import argparse
import hashlib
import json
from pathlib import Path
import shutil
import time
from zipfile import ZipFile, ZipInfo

from dimension_mods import FABRIC_LAUNCHER_SHA256, WORKSPACE, checksum, instance, server_ready
from idle import send
from tin_networks import copy_entries, fabric_command, free_port, launch, response, wait_for


FORCELOAD_CASES = {
    "console": (4057, 242, -647),
    "scheduled": (-4473, 242, 1305),
    "command_block": (7225, 242, 713),
    "chain_block": (-6199, 242, -1623),
    "minecart": (9953, 242, 2713),
}
COLD_CHUNK_CONTEXT = "execute in minecraft:the_end"
TEST_RESULT = r"Test (passed|failed)"
MINECART_SELECTOR = "@e[type=minecraft:command_block_minecart,tag=flow_cart,limit=1]"


def trace(label):
    return f'data modify storage flow:trace steps append value "{label}"'


def make_fixture(path, forceload=False):
    get_value = "scoreboard players get #value flowproof"
    skipped = "execute if score #missing flowproof matches 1 run"
    select = "execute as @e[type=minecraft:marker,tag=return_probe,sort=nearest] run"
    get_entity = "data get entity @s data.value"
    furthest = select.replace("sort=nearest", "sort=furthest")
    cases = {
        "run": f"return run {get_value}",
        "run_zero": "return run scoreboard players get #zero flowproof",
        "run_failure": "return run scoreboard players get #missing flowproof",
        "run_skip": f"return run {skipped} {get_value}",
        "skip_before_run": f"{skipped} return run {get_value}",
        "run_function": "return run function flow:leaf",
        "run_no_return": "return run function flow:no_return",
        "run_tag": "return run function #flow:pair",
        "run_tag_failed": "return run function #flow:failed",
        "run_tag_after_fallthrough": "return run function #flow:fallthrough",
        "as_return": f"return run {select} {get_entity}",
        "as_before_return": f"{select} return run {get_entity}",
        "as_literal_return": f"{select} return 11",
        "as_fallthrough": f"return run {furthest} function flow:conditional",
        "as_nested_return": f"return run {select} function flow:nested",
        "as_function_before_return": f"{select} return run function flow:nested",
        "as_function_all": f"return run {select} function flow:branch",
        "as_function_all_prefix": f"{select} return run function flow:branch",
        "store_inside": f"return run execute store result score #inside flowproof run {get_value}",
    }
    bodies = {
        "leaf": [trace("leaf"), "return -7"],
        "tail": [trace("tail"), "return 5"],
        "no_return": [trace("no_return")],
        "fail": [trace("fail"), "return fail"],
        "nested": ["execute if data entity @s data.skip run return 0", f"return run {get_entity}"],
        "branch": [trace("branch"), f"return run {get_entity}"],
        "conditional": [trace("branch"), f"execute unless data entity @s data.skip run return run {get_entity}"],
        **{name: [command, trace("after")] for name, command in cases.items()},
    }
    tags = {"pair": ["leaf", "tail"], "failed": ["fail", "tail"],
            "fallthrough": ["no_return", "tail"]}
    if forceload:
        bodies = {}
        tags = {}
        for mode, (x, y, z) in FORCELOAD_CASES.items():
            pos = f"{x} {y} {z}"
            bodies[f"{mode}/outer"] = [
                trace("outer-before"),
                f"execute store result score #inner flowproof run function flow:{mode}/child",
                trace("outer-after"),
                "return 29",
            ]
            bodies[f"{mode}/child"] = [
                trace("inner-before"),
                f"{COLD_CHUNK_CONTEXT} run forceload add {x} {z}",
                f"{COLD_CHUNK_CONTEXT} run setblock {pos} minecraft:gold_block",
                f"{COLD_CHUNK_CONTEXT} if block {pos} minecraft:gold_block run return -7",
                trace("inner-failed"),
                "return fail",
            ]
        bodies["scheduled/start"] = [
            "execute store result score #outer flowproof run function flow:scheduled/outer",
        ]
        for mode in ("command_block", "chain_block"):
            bodies[f"{mode}/start"] = [
                f"execute store result score #{mode} flowproof run function flow:{mode}/outer",
                "return 1",
            ]
        bodies["minecart/start"] = [
            "setblock 4 101 9 minecraft:air",
            "execute store result score #minecart flowproof run function flow:minecart/outer",
            "execute if score #inner flowproof matches -7 run return 1",
            "return fail",
        ]
    with ZipFile(path, "x") as jar:
        jar.writestr(ZipInfo("fabric.mod.json"), json.dumps({
            "schemaVersion": 1, "id": "flow_fixture", "version": "1.0.0",
        }))
        jar.writestr(ZipInfo("pack.mcmeta"), json.dumps({
            "pack": {"id": "flow_fixture", "min_format": 121, "max_format": 121,
                     "description": "Function flow fixture"},
        }))
        for name, lines in bodies.items():
            jar.writestr(ZipInfo(f"data/flow/function/{name}.mcfunction"), "\n".join(lines) + "\n")
        for name, values in tags.items():
            jar.writestr(ZipInfo(f"data/flow/tags/function/{name}.json"),
                         json.dumps({"values": [f"flow:{value}" for value in values]}))
    return cases


def pinned_jar(template, lock, role):
    entry = next(line.split() for line in (WORKSPACE / lock).read_text().splitlines()
                 if line.startswith(f"{role} "))
    jar = template / "mods" / Path(entry[1]).name
    checksum(jar, entry[2])
    return jar


def exercise(engine, log, cases):
    def command(line, pattern):
        return response(engine, log, line, pattern)[1]

    def set_score(name, value):
        response(engine, log, f"scoreboard players set #{name} flowproof {value}", rf"Set .* to {value}")

    def score(name):
        return int(command(f"scoreboard players get #{name} flowproof", rf"#{name} has (-?\d+)"))

    response(engine, log, "scoreboard objectives add flowproof dummy", r"Created new objective")
    set_score("value", -17)
    set_score("zero", 0)
    response(engine, log, "forceload add 1 1", r"Marked chunk")
    deadline = time.monotonic() + 30
    while command("execute if loaded 1 100 1", r"Test (passed|failed)") != "passed":
        if time.monotonic() >= deadline:
            raise RuntimeError(f"Overworld test chunk never loaded. Log: {log}")
        time.sleep(.2)
    for x, data in ((1, "value:11"), (3, "value:22,skip:1b")):
        response(engine, log, f'summon minecraft:marker {x} 100 1 {{Tags:["return_probe"],data:{{{data}}}}}',
                 r"Summoned new Marker")

    results = {}
    for name in cases:
        outcomes = []
        for kind in ("result", "success"):
            set_score(kind, 113)
            set_score("inside", 113)
            send(engine, "data remove storage flow:trace steps")
            response(engine, log, "data modify storage flow:trace steps set value []", r"Modified storage")
            send(engine, f"execute positioned 1 100 1 store {kind} score #{kind} flowproof run function flow:{name}")
            value = score(kind)
            steps = command("data get storage flow:trace steps",
                            r"has the following (?:contents|storage data): (\[[^\]]*\])")
            inside = score("inside") if name == "store_inside" else None
            outcomes.append((value, json.loads(steps), inside))
        results[name] = outcomes
    return results


def force_test(engine, log, clause, position):
    return response(engine, log, f"{COLD_CHUNK_CONTEXT} if {clause.format(pos=position)}",
                    TEST_RESULT)[1] == "passed"


def wait_for_forced_block(engine, log, position):
    deadline = time.monotonic() + 60
    while not force_test(engine, log, "loaded {pos}", position):
        if time.monotonic() >= deadline:
            raise RuntimeError(f"Forced chunk never loaded. Log: {log}")
        time.sleep(.2)
    return force_test(engine, log, "block {pos} minecraft:gold_block", position)


def exercise_loaded_predicate(engine, log, coordinates):
    x, y, z = coordinates
    adjacent = f"{x + 16} {y} {z}"
    target = f"{x} {y} {z}"

    # A neighboring chunk can be written because its terrain is loaded.
    response(engine, log, f"{COLD_CHUNK_CONTEXT} run setblock {adjacent} minecraft:emerald_block",
             r"Changed the block")
    if not force_test(engine, log, "block {pos} minecraft:emerald_block", adjacent):
        raise RuntimeError(f"Expected the neighboring terrain to be writable. Log: {log}")
    results = {
        "center": force_test(engine, log, "loaded {pos}", target),
        "above_build_limit": force_test(engine, log, "loaded {pos}", f"{x} 4096 {z}"),
        "neighbor": force_test(engine, log, "loaded {pos}", adjacent),
        "unless_neighbor": response(
            engine, log, f"{COLD_CHUNK_CONTEXT} unless loaded {adjacent}", TEST_RESULT,
        )[1] == "passed",
    }

    # Stop the original rift function at its guard after it reads the predicate.
    response(engine, log, f"{COLD_CHUNK_CONTEXT} run setblock {x + 16} {y + 1} {z} minecraft:emerald_block",
             r"Changed the block")
    response(engine, log, "scoreboard players set #loaded nullscape.temp 113", r"Set .* to 113")
    rift = "nullscape:link_rift/place_other_side"
    response(engine, log, f"{COLD_CHUNK_CONTEXT} positioned {adjacent} run function {rift}",
             rf"(?:Running function|Executed .* command\(s\) from function).*{rift}")
    result = response(engine, log, "scoreboard players get #loaded nullscape.temp",
                      r"#loaded has (-?\d+)")
    results["nullscape_loaded"] = int(result[1])
    return results


def exercise_command_blocks(engine, log):
    root, chain, tail = ("9 100 9", "10 100 9", "11 100 9")

    def cmd(line, pattern):
        return response(engine, log, line, pattern)

    def data(position):
        return int(cmd(f"data get block {position} SuccessCount",
                       r"block (?:data|contents): (-?\d+)")[1])

    def score(name):
        return int(cmd(f"scoreboard players get #{name} flowproof", rf"#{name} has (-?\d+)")[1])

    cmd("forceload add 9 9", r"Marked chunk")
    deadline = time.monotonic() + 30
    while cmd(f"execute if loaded {root}", TEST_RESULT)[1] != "passed":
        if time.monotonic() >= deadline:
            raise RuntimeError(f"Command block chunk never became ready. Log: {log}")
        time.sleep(.2)
    for mode in ("command_block", "chain_block"):
        position = " ".join(map(str, FORCELOAD_CASES[mode]))
        if force_test(engine, log, "loaded {pos}", position):
            raise RuntimeError(f"Expected a cold destination for {mode}. Log: {log}")
    for name in ("command_block", "chain_block", "chain_tail"):
        cmd(f"scoreboard players set #{name} flowproof 0", r"Set .* to 0")
    send(engine, "data remove storage flow:trace steps")
    cmd("data modify storage flow:trace steps set value []", r"Modified storage")
    cmd(f'setblock {tail} minecraft:chain_command_block[conditional=true,facing=east]{{auto:1b,Command:"scoreboard players add #chain_tail flowproof 1"}}',
        r"Changed the block")
    cmd(f'setblock {chain} minecraft:chain_command_block[conditional=true,facing=east]{{auto:1b,Command:"function flow:chain_block/start"}}',
        r"Changed the block")
    cmd(f'setblock {root} minecraft:command_block[facing=east]{{Command:"function flow:command_block/start"}}',
        r"Changed the block")
    cmd("setblock 8 100 9 minecraft:redstone_block", r"Changed the block")

    deadline = time.monotonic() + 15
    while score("chain_tail") == 0 and time.monotonic() < deadline:
        time.sleep(.2)
    steps = cmd("data get storage flow:trace steps",
                r"has the following (?:contents|storage data): (\[[^\]]*\])")[1]
    return dict(
        trace=json.loads(steps), scores=[score(name) for name in ("command_block", "chain_block", "chain_tail")],
        success=[data(pos) for pos in (root, chain, tail)],
        gold=[force_test(engine, log, "block {pos} minecraft:gold_block",
                         " ".join(map(str, FORCELOAD_CASES[mode])))
              for mode in ("command_block", "chain_block")],
    )


def exercise_command_minecart(engine, log):
    position = " ".join(map(str, FORCELOAD_CASES["minecart"]))

    def query(command, pattern):
        return response(engine, log, command, pattern)[1]

    if force_test(engine, log, "loaded {pos}", position):
        raise RuntimeError(f"Expected a cold minecart destination. Log: {log}")
    response(engine, log, "scoreboard players set #minecart flowproof 113", r"Set .* to 113")
    response(engine, log, "scoreboard players set #inner flowproof 113", r"Set .* to 113")
    send(engine, "data remove storage flow:trace steps")
    response(engine, log, "data modify storage flow:trace steps set value []", r"Modified storage")
    response(engine, log, "setblock 4 100 9 minecraft:redstone_block", r"Changed the block")
    response(engine, log, "setblock 4 101 9 minecraft:activator_rail", r"Changed the block")
    response(engine, log, 'summon minecraft:command_block_minecart 4.5 101.1 9.5 '
             '{Tags:["flow_cart"],Command:"function flow:minecart/start",TrackOutput:1b}',
             r"Summoned new")
    deadline = time.monotonic() + 20
    while (outer := int(query("scoreboard players get #minecart flowproof",
                              r"#minecart has (-?\d+)"))) == 113:
        if time.monotonic() >= deadline:
            raise RuntimeError(f"Minecart did not activate on the rail. Log: {log}")
        time.sleep(.2)
    trace = query("data get storage flow:trace steps",
                  r"has the following (?:contents|storage data): (\[[^\]]*\])")
    return dict(
        trace=json.loads(trace), outer=outer,
        inner=int(query("scoreboard players get #inner flowproof", r"#inner has (-?\d+)")),
        success=int(query(f"data get entity {MINECART_SELECTOR} SuccessCount", r"entity data: (-?\d+)")),
        output=query(f"execute if data entity {MINECART_SELECTOR} LastOutput", TEST_RESULT) == "passed",
        gold=wait_for_forced_block(engine, log, position),
    )


def exercise_forceload(engine, log):
    def score(name):
        return int(response(engine, log, f"scoreboard players get #{name} flowproof",
                            rf"#{name} has (-?\d+)")[1])

    response(engine, log, "scoreboard objectives add flowproof dummy", r"Created new objective")
    results = {}
    for mode in ("console", "scheduled"):
        coordinates = FORCELOAD_CASES[mode]
        position = " ".join(str(count) for count in coordinates)
        if force_test(engine, log, "loaded {pos}", position):
            raise RuntimeError(f"Expected a cold chunk in the End. Log: {log}")
        for name in ("inner", "outer"):
            response(engine, log, f"scoreboard players set #{name} flowproof 113", r"Set .* to 113")
        send(engine, "data remove storage flow:trace steps")
        response(engine, log, "data modify storage flow:trace steps set value []", r"Modified storage")
        if mode == "scheduled":
            send(engine, "schedule function flow:scheduled/start 3t")
        else:
            send(engine, "execute store result score #outer flowproof run function flow:console/outer")
        deadline = time.monotonic() + 60
        while score("outer") == 113:
            if time.monotonic() >= deadline:
                raise RuntimeError(f"Function never reported a result. Log: {log}")
            time.sleep(.2)
        steps = response(engine, log, "data get storage flow:trace steps",
                         r"has the following (?:contents|storage data): (\[[^\]]*\])")[1]
        results[mode] = dict(trace=json.loads(steps), child=score("inner"), caller=score("outer"),
                             placed_gold=wait_for_forced_block(engine, log, position))
    results["command_blocks"] = exercise_command_blocks(engine, log)
    results["minecart"] = exercise_command_minecart(engine, log)
    results["loaded_predicate"] = exercise_loaded_predicate(engine, log, FORCELOAD_CASES["console"])
    return results


def verify_forceload_restart(engine, log):
    for coordinates in FORCELOAD_CASES.values():
        position = " ".join(str(count) for count in coordinates)
        if not wait_for_forced_block(engine, log, position):
            raise RuntimeError(f"Gold block did not survive restart. Log: {log}")
    deadline = time.monotonic() + 30
    while response(engine, log, f"execute if entity {MINECART_SELECTOR}", TEST_RESULT)[1] != "passed":
        if time.monotonic() >= deadline:
            raise RuntimeError(f"Command minecart did not survive restart. Log: {log}")
        time.sleep(.2)
    # Java resets this counter as it publishes the saved command to the entity tracker.
    result = response(engine, log, f"data get entity {MINECART_SELECTOR} SuccessCount",
                      r"entity data: (-?\d+)")[1]
    if int(result) != 0:
        raise RuntimeError(f"Minecart success count at restart was {result}. Log: {log}")
    response(engine, log, f"execute if data entity {MINECART_SELECTOR} LastOutput", r"Test passed")



def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("java", "fabric-template", "launcher", "host", "native-template", "work"):
        parser.add_argument(f"--{option}", required=True, type=lambda path: Path(path).resolve())
    parser.add_argument("--forceload", action="store_true",
                        help="Compare forced chunk writes from functions, command blocks and a command minecart.")
    args = parser.parse_args()
    args.work.mkdir()
    fixture = args.work / "flow-fixture.jar"
    cases = make_fixture(fixture, args.forceload)

    def run(engine, log):
        if args.forceload:
            return exercise_forceload(engine, log)
        return exercise(engine, log, cases)
    with fixture.open("rb") as stream:
        print("Fixture SHA-256", hashlib.file_digest(stream, "sha256").hexdigest(), flush=True)

    fabric = args.work / "fabric"
    checksum(args.fabric_template / "fabric-server.jar", FABRIC_LAUNCHER_SHA256)
    api = pinned_jar(args.fabric_template, "content-artifacts.lock", "fabric-api")
    nullscape = pinned_jar(args.fabric_template, "worldgen-artifacts.lock", "nullscape")
    instance(args.fabric_template, fabric, [api, nullscape, fixture])
    properties = fabric / "server.properties"
    with properties.open("a") as stream:
        stream.write("initial-enabled-packs=vanilla\n")
    fabric_log = fabric / "server.log"
    with launch(fabric_command(args.java), fabric, fabric_log) as engine:
        server_ready(engine, fabric_log)
        expected = run(engine, fabric_log)
    reference = (
        expected == {
            name: dict(trace=["outer-before", "inner-before", "outer-after"],
                       child=-7, caller=29, placed_gold=True)
            for name in ("console", "scheduled")
        } | {"loaded_predicate": dict(center=True, above_build_limit=True, neighbor=False,
                                    unless_neighbor=True, nullscape_loaded=0),
             "command_blocks": dict(
                 trace=["outer-before", "inner-before", "outer-after"] * 2,
                 scores=[29, 29, 1], success=[1, 1, 1], gold=[True, True],
             ),
             "minecart": dict(trace=["outer-before", "inner-before", "outer-after"],
                              outer=29, inner=-7, success=1, gold=True, output=True),
             } if args.forceload else expected["run"] == [(-17, [], None), (1, [], None)]
    )
    if not reference:
        raise RuntimeError(f"Unexpected reference result. Log: {fabric_log}")

    native = args.work / "native"
    paths = ("pumpkin.toml", "plugins", ".aot-cache")
    copy_entries(args.native_template, native, paths)
    (native / "mods").mkdir()
    shutil.copy2(nullscape, native / "mods")
    shutil.copy2(fixture, native / "mods")
    native_log = native / "server.log"
    command = ["/usr/bin/env", "PATH=", args.launcher, "run-content-aot",
               native, args.host, str(free_port())]
    with launch(command, native, native_log) as engine:
        wait_for(engine, native_log, lambda report: "FABRIC_EXPERIMENT_READY" in report, 60)
        maps = Path(f"/proc/{engine.pid}/maps").read_text()
        if "libjvm" in maps or "libjli" in maps or "/module.so" not in maps:
            raise RuntimeError(f"Expected an AOT extension and no JVM. Log: {native_log}")
        if "Módulo AOT reutilizado" not in native_log.read_text():
            raise RuntimeError(f"Expected a warm native plugin cache. Log: {native_log}")
        actual = run(engine, native_log)

    mismatches = []
    for case in expected:
        if actual[case] != expected[case]:
            mismatches.append(f"{case}: Fabric {expected[case]}, Pumpkin {actual[case]}")
    if mismatches:
        raise SystemExit("\n".join(mismatches))
    if args.forceload:
        for directory, launch_command, ready in (
            (fabric, fabric_command(args.java), server_ready),
            (native, command, lambda engine, log: wait_for(
                engine, log, lambda text: "FABRIC_EXPERIMENT_READY" in text, 60)),
        ):
            reload_log = directory / "reload.log"
            with launch(launch_command, directory, reload_log) as engine:
                ready(engine, reload_log)
                verify_forceload_restart(engine, reload_log)
        print("Function results, block writes and loaded predicates agreed with Fabric.")
        print("All five gold blocks and the minecart output survived restart.")
    else:
        print(f"Both servers matched across {len(cases)} cases and two stores per case.")


if __name__ == "__main__":
    main()

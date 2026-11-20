"""Measure repeating command blocks and check overlapping cold chunk requests."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import statistics
import time
from zipfile import ZipFile, ZipInfo

from dimension_mods import FABRIC_LAUNCHER_SHA256, checksum, instance, server_ready
from function_returns import COLD_CHUNK_CONTEXT, force_test, pinned_jar
from idle import ANSI, cpu_ticks, memory_kib, send
from tin_networks import copy_entries, fabric_command, free_port, launch, response, tick_report, wait_for


OBJECTIVE = "repeatbench"
COLD = ((9921, 242, -2073), (-9231, 242, 4127))
GAME_TIME = r"The (?:game )?time is (\d+) tick"


def build_fixture(path):
    bodies = {
        "step": [
            "$scoreboard players add #warm$(slot) repeatbench 1",
            "return run function repeatbench:finish",
        ],
        "finish": ["return 1"],
    }
    for slot, (x, y, z) in enumerate(COLD):
        bodies[f"cold/{slot}"] = [
            f"scoreboard players add #started{slot} {OBJECTIVE} 1",
            f"{COLD_CHUNK_CONTEXT} run forceload add {x} {z}",
            f"{COLD_CHUNK_CONTEXT} run setblock {x} {y} {z} minecraft:gold_block",
            f"{COLD_CHUNK_CONTEXT} unless block {x} {y} {z} minecraft:gold_block run return fail",
            f"scoreboard players add #done{slot} {OBJECTIVE} 1",
            "setblock ~ ~ ~ minecraft:air",
            "return 1",
        ]
    with ZipFile(path, "x") as jar:
        resources = {
            "fabric.mod.json": {"schemaVersion": 1, "id": "repeat_bench", "version": "1.0.0"},
            "pack.mcmeta": {"pack": {"id": "repeat_bench", "min_format": 121, "max_format": 121,
                                     "description": "Repeating command load fixture"}},
        }
        for name, value in resources.items():
            jar.writestr(ZipInfo(name), json.dumps(value))
        for name, lines in bodies.items():
            jar.writestr(ZipInfo(f"data/repeatbench/function/{name}.mcfunction"), "\n".join(lines) + "\n")


def repeater(x, z, command, active):
    return (f"setblock {x} 100 {z} minecraft:repeating_command_block"
            f'{{auto:{int(active)}b,TrackOutput:0b,Command:"{command}"}}')


def prepare(process, log, blocks, active):
    response(process, log, "gamerule command_block_output false", r"command_block_output.*false")
    response(process, log, f"scoreboard objectives add {OBJECTIVE} dummy", r"Created new objective")
    response(process, log, "forceload add 8 8", r"Marked chunk")
    deadline = time.monotonic() + 60
    while response(process, log, "execute if loaded 8 100 8", r"Test (passed|failed)")[1] != "passed":
        if time.monotonic() >= deadline:
            raise RuntimeError(f"Overworld work chunk never became active. Log: {log}")
        time.sleep(.2)
    response(process, log, "tick freeze", r"The game is frozen")
    setup = []
    for slot in range(blocks):
        setup.extend((
            f"scoreboard players set #warm{slot} {OBJECTIVE} 0",
            repeater(1 + slot % 8, 1 + slot // 8, f"function repeatbench:step {{slot:{slot}}}", active),
        ))
    setup.append("time query gametime")
    offset = log.stat().st_size
    response(process, log, "\n".join(setup), GAME_TIME)
    report = ANSI.sub("", log.read_bytes()[offset:].decode(errors="replace"))
    if len(re.findall(r"Changed the block at ", report)) != blocks:
        raise RuntimeError(f"Failed to place all repeating blocks. Log: {log}")


def snapshot(process, log, names):
    commands = [f"scoreboard players get #{name} {OBJECTIVE}" for name in names]
    commands.append("time query gametime")
    offset = log.stat().st_size
    game_time = response(process, log, "\n".join(commands), GAME_TIME)
    report = ANSI.sub("", log.read_bytes()[offset:].decode(errors="replace"))
    values = {name: int(count) for name, count in re.findall(r"#(\w+) has (-?\d+)", report)}
    if values.keys() != set(names):
        raise RuntimeError(f"Missing scores for {set(names) - values.keys()}. Log: {log}")
    return int(game_time[1]), values


def cold_requests(process, log):
    commands = []
    for slot, (x, y, z) in enumerate(COLD):
        pos = f"{x} {y} {z}"
        if force_test(process, log, "loaded {pos}", pos):
            raise RuntimeError(f"Expected cold destination {pos}. Log: {log}")
        for prefix in ("started", "done"):
            commands.append(f"scoreboard players set #{prefix}{slot} {OBJECTIVE} 0")
        commands.append(repeater(10, slot + 1, f"function repeatbench:cold/{slot}", True))
    commands.append("time query gametime")
    start_tick = int(response(process, log, "\n".join(commands), GAME_TIME)[1])
    clock = time.monotonic()
    response(process, log, "tick unfreeze", r"The game is running normally")
    deadline = clock + 60
    names = [f"{prefix}{slot}" for prefix in ("started", "done") for slot in range(len(COLD))]
    overlapping = False
    while True:
        tick, scores = snapshot(process, log, names)
        overlapping |= all(scores[f"started{slot}"] == 1 and scores[f"done{slot}"] == 0
                           for slot in range(len(COLD)))
        if any(value > 1 for value in scores.values()):
            raise RuntimeError(f"Cold command started or completed more than once: {scores}. Log: {log}")
        if all(value == 1 for value in scores.values()):
            break
        if time.monotonic() >= deadline:
            raise RuntimeError(f"Cold commands did not finish: {scores}. Log: {log}")
        time.sleep(.2)
    elapsed = time.monotonic() - clock
    for slot, (x, y, z) in enumerate(COLD):
        if not force_test(process, log, "block {pos} minecraft:gold_block", f"{x} {y} {z}"):
            raise RuntimeError(f"Cold command did not place gold at {(x, y, z)}. Log: {log}")
        response(process, log, f"execute if block 10 100 {slot + 1} minecraft:air", r"Test passed")
    _, final_scores = snapshot(process, log, names)
    if final_scores != scores:
        raise RuntimeError(f"Cold commands ran again after completion: {final_scores}. Log: {log}")
    return {"elapsed_seconds": elapsed, "ticks": tick - start_tick, "counts": scores,
            "observed_overlapping_wait": overlapping}


def measure(args, kind, active, directory, fixture, api, nullscape):
    if kind == "fabric":
        instance(args.fabric_template, directory, [api, nullscape, fixture])
        command = fabric_command(args.java)
    else:
        copy_entries(args.native_template, directory, ("pumpkin.toml", "plugins", ".aot-cache"))
        (directory / "mods").mkdir()
        for jar in (nullscape, fixture):
            shutil.copy2(jar, directory / "mods")
        command = ["/usr/bin/env", "PATH=", args.launcher, "run-content-aot",
                   directory, args.host, str(free_port())]
    log = directory / "server.log"
    with launch(command, directory, log) as process:
        if kind == "fabric":
            server_ready(process, log)
        else:
            wait_for(process, log, lambda report: "FABRIC_EXPERIMENT_READY" in report, 60)
            maps = Path(f"/proc/{process.pid}/maps").read_text()
            if "libjvm" in maps or "libjli" in maps or "/module.so" not in maps or (
                "Módulo AOT reutilizado" not in log.read_text()
            ):
                raise RuntimeError(f"Expected a warm module and no JVM. Log: {log}")
        prepare(process, log, args.blocks, active)
        response(process, log, "tick unfreeze", r"The game is running normally")
        time.sleep(args.settle)
        response(process, log, "tick freeze", r"The game is frozen")
        time.sleep(.2)
        names = [f"warm{slot}" for slot in range(args.blocks)]
        before, previous = snapshot(process, log, names)
        response(process, log, "tick unfreeze", r"The game is running normally")

        samples = []
        clock = time.monotonic()
        cpu_start = cpu_ticks(process.pid)
        for second in range(1, args.seconds + 1):
            time.sleep(max(0, clock + second - time.monotonic()))
            rss, peak = memory_kib(process.pid)
            samples.append(rss)
        duration = time.monotonic() - clock
        cpu = (cpu_ticks(process.pid) - cpu_start) / os.sysconf("SC_CLK_TCK")
        offset = log.stat().st_size
        send(process, "tick query")
        timing = wait_for(process, log, tick_report, 20, offset)
        response(process, log, "tick freeze", r"The game is frozen")
        time.sleep(.2)
        after, current = snapshot(process, log, names)
        ticks = after - before
        expected = ticks if active else 0
        bad = {name: value - previous[name] for name, value in current.items()
               if value - previous[name] != expected}
        if ticks < args.seconds * 10 or bad:
            raise RuntimeError(f"Repeater cadence mismatch across {ticks} ticks: {bad}. Log: {log}")
        cold = cold_requests(process, log) if active else None
    return {
        **timing, "engine": kind, "active": active, "repeaters": args.blocks,
        "ticks": ticks, "completed": expected * args.blocks, "cold": cold,
        "rss_mib": statistics.median(samples) / 1024, "peak_rss_mib": peak / 1024,
        "cpu_percent_of_one_core": 100 * cpu / duration,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("java", "launcher", "host", "fabric-template", "native-template", "work"):
        parser.add_argument(f"--{name}", type=lambda path: Path(path).resolve(), required=True)
    parser.add_argument("--blocks", type=int, choices=range(1, 65), metavar="1..64", default=64)
    parser.add_argument("--seconds", type=int, default=8)
    parser.add_argument("--settle", type=int, default=6)
    parser.add_argument("--rounds", type=int, default=3)
    args = parser.parse_args()
    if args.seconds < 5 or args.settle < 0 or args.rounds < 1:
        parser.error("Use at least 5 sample seconds and one round.")
    args.work.mkdir()
    checksum(args.fabric_template / "fabric-server.jar", FABRIC_LAUNCHER_SHA256)
    api = pinned_jar(args.fabric_template, "content-artifacts.lock", "fabric-api")
    nullscape = pinned_jar(args.fabric_template, "worldgen-artifacts.lock", "nullscape")
    fixture = args.work / "repeat-bench.jar"
    build_fixture(fixture)
    with fixture.open("rb") as source:
        print(json.dumps({"fixture_sha256": hashlib.file_digest(source, "sha256").hexdigest()}), flush=True)
    for run in range(args.rounds):
        engines = ("fabric", "pumpkin") if run % 2 == 0 else ("pumpkin", "fabric")
        for active in (False, True):
            for engine in engines:
                directory = args.work / f"{run + 1}-{engine}-{'active' if active else 'control'}"
                stats = measure(args, engine, active, directory, fixture, api, nullscape)
                print(json.dumps({"round": run + 1, **stats}), flush=True)


if __name__ == "__main__":
    main()

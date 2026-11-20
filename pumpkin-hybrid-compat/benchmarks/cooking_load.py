"""Measure Fabric and native Pumpkin with equivalent loaded Better Craftables furnaces."""

import argparse
from hashlib import file_digest
import json
import os
from pathlib import Path
import re
import shutil
import statistics
import time

from dimension_mods import FABRIC_LAUNCHER_SHA256, SEED, checksum, instance, server_ready
from furnace_recipes import artifact
from idle import ANSI, cpu_ticks, memory_kib, send
from tin_networks import (
    FABRIC_FILES,
    copy_entries,
    fabric_command,
    fabric_properties,
    free_port,
    launch,
    response,
    tick_report,
    wait_for,
)

POINTS = [f"{x} 101 {z}" for z in range(16) for x in range(16)]
GAME_TIME = r"The game time is (\d+) tick"
COOKING_TIME = re.compile(r"(\d+), 101, (\d+) has the following block data: (\d+)")


def batch(process, log, commands):
    offset = log.stat().st_size
    tick = response(process, log, "\n".join((*commands, "time query gametime")), GAME_TIME, 90)[1]
    report = ANSI.sub("", log.read_bytes()[offset:].decode(errors="replace"))
    return int(tick), report


def snapshot(process, log):
    tick, report = batch(process, log, (f"data get block {pos} cooking_time_spent" for pos in POINTS))
    progress = {f"{x} 101 {z}": int(value) for x, z, value in COOKING_TIME.findall(report)}
    if progress.keys() != set(POINTS):
        raise RuntimeError(f"Expected progress from all {len(POINTS)} furnaces. {log}")
    return tick, progress


def affinity(args, command):
    return ["taskset", "-c", args.cpus, *command]


def start_ready(process, log, native, cache):
    if native:
        wait_for(process, log, lambda report: "FABRIC_EXPERIMENT_READY" in report and
                 (cache is None or f"Módulo AOT {cache}" in report), 100)
        maps = Path(f"/proc/{process.pid}/maps").read_text()
        if "libjvm" in maps or "libjli" in maps or "/module.so" not in maps:
            raise RuntimeError(f"Expected a native module without JVM. {log}")
    else:
        server_ready(process, log)


def prepare(args, native, mods, plugin, snapshots):
    engine = "pumpkin" if native else "fabric"
    directory = args.work / f"prepare-{engine}"
    if native:
        (directory / "mods").mkdir(parents=True)
        (directory / "plugins").mkdir()
        config = (args.pumpkin_template / "pumpkin.toml").read_text()
        settings = re.sub(r"(?m)^default_level_name\s*=.*$", 'default_level_name = "world"', config)
        settings = re.sub(r"(?m)^seed\s*=.*$", f'seed = "{SEED}"', settings)
        (directory / "pumpkin.toml").write_text(settings)
        shutil.copy2(plugin, directory / "plugins")
        shutil.copy2(mods[0], directory / "mods")
        command = [args.launcher, "run-content-aot", directory, args.host, str(free_port())]
    else:
        instance(args.fabric_template, directory, mods)
        command = fabric_command(args.java)
    log = directory / "prepare.log"
    with launch(affinity(args, command), directory, log) as process:
        start_ready(process, log, native, "compilado")
        response(process, log, "forceload add 8 8", r"Marked chunk")
        for _ in range(20):
            if response(process, log, "execute if loaded 8 101 8", r"Test (passed|failed)")[1] == "passed":
                break
            time.sleep(.5)
        else:
            raise RuntimeError(f"Furnace chunk did not load. {log}")
        response(process, log, "gamerule random_tick_speed 0", r"Game rule")
        response(process, log, "gamerule spawn_mobs false", r"Game rule")
        response(process, log, "fill 0 101 0 15 101 7 minecraft:furnace", r"filled 128 block")
        response(process, log, "fill 0 101 8 15 101 15 minecraft:blast_furnace", r"filled 128 block")
        response(process, log, "tick freeze", r"The game is frozen")
        response(process, log, "save-all flush", r"Saved the game", 45)
        world = directory / "world"
        shutil.copytree(world, snapshots[engine, False], ignore=shutil.ignore_patterns("session.lock"))
        _, report = batch(process, log, (
            f'data merge block {pos} {{cooking_total_time:1600,Items:[{{Slot:0b,id:"minecraft:raw_gold_block",count:1}},'
            '{Slot:1b,id:"minecraft:coal_block",count:1}]}'
            for pos in POINTS
        ))
        if report.count("Modified block data of") != len(POINTS):
            raise RuntimeError(f"Failed to load all furnaces. {log}")
    shutil.copytree(world, snapshots[engine, True], ignore=shutil.ignore_patterns("session.lock"))
    return directory


def measure(args, engine, world, run, active, template):
    native = engine != "fabric"
    directory = args.work / f"{run}-{engine}-{'active' if active else 'control'}"
    port = free_port()
    if native:
        copy_entries(template, directory, ("pumpkin.toml", "plugins", "mods", ".aot-cache"))
        host = args.baseline_host if engine == "baseline" else args.host
        command = ["/usr/bin/env", "PATH=", args.launcher, "run-content-aot",
                   directory, host, str(port)]
    else:
        files = tuple(name for name in FABRIC_FILES if (template / name).exists())
        copy_entries(template, directory, files)
        fabric_properties(directory / "server.properties", port, False)
        command = fabric_command(args.java)
    shutil.copytree(world, directory / "world")
    log = directory / "measurement.log"
    launch_time = time.monotonic()
    with launch(affinity(args, command), directory, log) as process:
        start_ready(process, log, native, "reutilizado")
        ready = time.monotonic() - launch_time
        time.sleep(args.settle)
        response(process, log, "tick freeze", r"The game is frozen")
        before, initial = snapshot(process, log)
        if active and not all(0 < count < 800 for count in initial.values()):
            raise RuntimeError(f"All ovens must be cooking at the start. {log}")
        response(process, log, "tick unfreeze", r"The game is running normally")

        start = time.monotonic()
        cpu_before = cpu_ticks(process.pid)
        samples = []
        for second in range(1, args.seconds + 1):
            time.sleep(max(0, start + second - time.monotonic()))
            rss, peak = memory_kib(process.pid)
            samples.append(rss)
        elapsed = time.monotonic() - start
        cpu = (cpu_ticks(process.pid) - cpu_before) / os.sysconf("SC_CLK_TCK")
        offset = log.stat().st_size
        send(process, "tick query")
        timing = wait_for(process, log, tick_report, 20, offset)
        response(process, log, "tick freeze", r"The game is frozen")
        after, final = snapshot(process, log)
        ticks = after - before
        expected = ticks if active else 0
        missing = [pos for pos in POINTS if final[pos] - initial[pos] != expected]
        if ticks < args.seconds * 19 or missing:
            raise RuntimeError(f"Unexpected progress at {missing[:8]} across {ticks} ticks. {log}")

    return {
        "round": run, "engine": engine, "active_furnaces": len(POINTS) if active else 0,
        "ticks": ticks, "verified_cooking_ticks": len(POINTS) * expected,
        "ready_seconds": ready, "sample_seconds": elapsed, **timing,
        "rss_mib": statistics.median(samples) / 1024, "peak_rss_mib": peak / 1024,
        "cpu_percent_of_one_core": 100 * cpu / elapsed,
    }


def digest(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("java", "fabric-template", "pumpkin-template", "launcher", "host", "mod-directory", "work"):
        parser.add_argument(f"--{name}", type=lambda path: Path(path).resolve(), required=True)
    parser.add_argument("--baseline-host", type=lambda path: Path(path).resolve(),
                        help="compare two Pumpkin builds on the same worlds instead of running Fabric")
    parser.add_argument("--cpus", required=True, help="four logical CPUs, one thread per core")
    parser.add_argument("--rounds", type=int, default=3)
    parser.add_argument("--settle", type=int, default=7)
    parser.add_argument("--seconds", type=int, default=12)
    args = parser.parse_args()
    if args.rounds < 1 or args.settle < 3 or args.seconds < 6 or args.settle + args.seconds > 30:
        parser.error("Require positive rounds, at least 3 seconds settling, and a 6–30 second window before completion")
    args.work.mkdir()
    if not args.baseline_host:
        checksum(args.fabric_template / "fabric-server.jar", FABRIC_LAUNCHER_SHA256)
    better = artifact("worldgen-artifacts.lock", "better-craftables", args.mod_directory)
    plugin = artifact("content-artifacts.lock", "simple-join-messages", args.pumpkin_template)
    snapshots = {(engine, active): args.work / f"{engine}-world-{'active' if active else 'control'}"
                 for engine in ("fabric", "pumpkin") for active in (False, True)}
    metadata = {
        "cpus": args.cpus, "settle": args.settle, "seconds": args.seconds,
        "host_sha256": digest(args.host), "launcher_sha256": digest(args.launcher),
    }
    if args.baseline_host:
        metadata["baseline_host_sha256"] = digest(args.baseline_host)
    print(json.dumps(metadata), flush=True)
    if args.baseline_host:
        templates = {}
        reference = "baseline"
    else:
        api = artifact("content-artifacts.lock", "fabric-api", args.fabric_template)
        templates = {"fabric": prepare(args, False, [better, api], plugin, snapshots)}
        reference = "fabric"
    templates["pumpkin"] = prepare(args, True, [better], plugin, snapshots)
    if args.baseline_host:
        # Different builds can use distinct cache keys even for the same plugin JAR.
        directory = templates["pumpkin"]
        log = directory / "prepare-baseline.log"
        command = [args.launcher, "run-content-aot", directory, args.baseline_host, str(free_port())]
        with launch(affinity(args, command), directory, log) as process:
            start_ready(process, log, True, None)
    cases = [(reference, False), ("pumpkin", False), (reference, True), ("pumpkin", True)]
    for run in range(1, args.rounds + 1):
        order = cases if run % 2 else list(reversed(cases))
        for engine, active in order:
            world_engine = "pumpkin" if engine == "baseline" else engine
            result = measure(args, engine, snapshots[world_engine, active], run, active, templates[world_engine])
            print(json.dumps(result), flush=True)


if __name__ == "__main__":
    main()

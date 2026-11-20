"""Compare Bedrock to Obsidian's published Fabric JAR with native Pumpkin."""

import argparse
from pathlib import Path
import shutil
import time

from dimension_mods import FABRIC_LAUNCHER_SHA256, checksum, instance, server_ready
from join_play_time import PLAYER, download_artifact
from tin_networks import fabric_command, fabric_properties, free_port, launch, launch_client, response, wait_for


DIMENSIONS = ("minecraft:overworld", "minecraft:the_nether")
PROBE = "9 110 8"
CONTROL = "10 110 8"


def command(server, log, line, pattern):
    return response(server, log, line, pattern, 15)


def check_blocks(server, log, dimension, expected):
    for pos, block in ((PROBE, expected), (CONTROL, "gold_block")):
        state = command(server, log, f"execute in {dimension} if block {pos} minecraft:{block}",
                        r"Test (passed|failed)")
        if state[1] != "passed":
            raise RuntimeError(f"Expected {block} at {dimension} {pos}. Log: {log}")


def exercise(args, folder, server_command, port, native, active):
    for phase in ("cold", "warm") if active else ("cold",):
        log = folder / f"{phase}.log"
        with launch(server_command, folder, log) as server:
            if native:
                wait_for(server, log, lambda text: "FABRIC_EXPERIMENT_READY" in text, 60)
                maps = Path(f"/proc/{server.pid}/maps").read_text()
                cache = "compilado" if phase == "cold" else "reutilizado"
                if ("libjvm" in maps or "libjli" in maps or "/module.so" not in maps
                        or not any(f"Módulo AOT {cache}" in line and "(SimpleJoinMessages)" in line
                                   for line in log.read_text().splitlines())):
                    raise RuntimeError(f"Expected a native Bukkit module without Java. Log: {log}")
            else:
                server_ready(server, log)

            client_dir = folder / f"client-{phase}"
            with launch_client(args.client_command, port, PLAYER, client_dir, False):
                joined = f"[+] {PLAYER}" if native else f"{PLAYER} joined the game"
                wait_for(server, log, lambda text: joined in text, 75)
                if phase == "cold":
                    command(server, log, f"gamemode spectator {PLAYER}", rf"{PLAYER}.*Spectator")
                for dimension in DIMENSIONS:
                    command(server, log, f"execute in {dimension} run tp {PLAYER} 8 110 8", r"Teleported")
                    deadline = time.monotonic() + 45
                    while command(server, log, f"execute in {dimension} if loaded {PROBE}",
                                  r"Test (passed|failed)")[1] != "passed":
                        if time.monotonic() >= deadline:
                            raise RuntimeError(f"Expected loaded chunk in {dimension}. Log: {log}")
                        time.sleep(.2)
                    if phase == "cold":
                        command(server, log, "tick freeze", r"The game is frozen")
                        for pos, block in ((PROBE, "bedrock"), (CONTROL, "gold_block")):
                            command(server, log, f"execute in {dimension} run setblock {pos} minecraft:{block}",
                                    r"Changed the block at")
                        check_blocks(server, log, dimension, "bedrock")
                        command(server, log, "tick unfreeze", r"The game is running normally")
                        time.sleep(1)
                    expected = "obsidian" if active else "bedrock"
                    check_blocks(server, log, dimension, expected)
                    print(folder.name, phase, dimension, expected, "gold_block", flush=True)
        if native:
            server_command = ["/usr/bin/env", "PATH=", *server_command]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("java", "launcher", "host", "fabric-template", "client-command", "work"):
        parser.add_argument(f"--{option}", type=lambda path: Path(path).resolve(), required=True)
    args = parser.parse_args()
    checksum(args.fabric_template / "fabric-server.jar", FABRIC_LAUNCHER_SHA256)
    args.work.mkdir()
    jar = download_artifact("worldgen-artifacts.lock", "bedrock-to-obsidian", args.work)
    api = download_artifact("content-artifacts.lock", "fabric-api", args.work)
    plugin = download_artifact("content-artifacts.lock", "simple-join-messages", args.work)
    for active in (False, True):
        fabric = args.work / ("fabric" if active else "fabric-control")
        instance(args.fabric_template, fabric, [api, jar] if active else [api])
        port = free_port()
        properties = fabric / "server.properties"
        fabric_properties(properties, port, True)
        lines = [line for line in properties.read_text().splitlines() if not line.startswith("white-list=")]
        properties.write_text("\n".join([*lines, "white-list=false", ""]))
        exercise(args, fabric, fabric_command(args.java), port, native=False, active=active)

    native = args.work / "pumpkin"
    (native / "mods").mkdir(parents=True)
    (native / "plugins").mkdir()
    shutil.copy2(jar, native / "mods" / "world-rules.jar")
    shutil.copy2(plugin, native / "plugins")
    port = free_port()
    server_command = [args.launcher, "run-content-aot", native, args.host, str(port)]
    exercise(args, native, server_command, port, native=True, active=True)


if __name__ == "__main__":
    main()

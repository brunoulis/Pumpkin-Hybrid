"""Compare the published Join Play Time JAR on Fabric and on native Pumpkin."""

import argparse
from pathlib import Path
import re
import shutil
import time
from urllib.request import Request, urlopen

from dimension_mods import FABRIC_LAUNCHER_SHA256, WORKSPACE, checksum, instance, server_ready
from tin_networks import fabric_command, fabric_properties, free_port, launch, launch_client, response, wait_for


PLAYER = "PumpkinBench"
COUNTERS = ("days", "hours", "minutes")


def download_artifact(lock, role, destination):
    _, name, digest, url = next(
        line.split() for line in (WORKSPACE / lock).read_text().splitlines()
        if line.startswith(f"{role} ")
    )
    path = destination / Path(name).name
    request = Request(url, headers={"User-Agent": "Pumpkin-Hybrid/join-play-time-comparison"})
    with urlopen(request, timeout=60) as source, path.open("xb") as target:
        shutil.copyfileobj(source, target)
    checksum(path, digest)
    return path


def wait_score(server, log, counter, expected):
    deadline = time.monotonic() + 12
    while True:
        match = response(
            server, log, f"scoreboard players get {PLAYER} jpt.{counter}",
            rf"{PLAYER} has (-?\d+)|No score for|Can't get value", 4,
        )
        actual = int(match[1]) if match[1] is not None else None
        if actual == expected:
            return
        if time.monotonic() >= deadline:
            raise RuntimeError(f"jpt.{counter}: expected {expected}, got {actual}. Log: {log}")
        time.sleep(.2)


def wait_time(server, log, days, hours, minutes):
    for counter, value in zip(COUNTERS, (days, hours, minutes), strict=True):
        wait_score(server, log, counter, value)


def set_score(server, log, counter, value):
    response(server, log, f"scoreboard players set {PLAYER} jpt.{counter} {value}", r"Set")


def exercise(args, engine, folder, command, port):
    for phase in ("cold", "warm"):
        log = folder / f"{phase}.log"
        if engine == "pumpkin" and phase == "warm":
            command = ["/usr/bin/env", "PATH=", *command]
        with launch(command, folder, log) as server:
            if engine == "fabric":
                server_ready(server, log)
            else:
                wait_for(server, log, lambda text: "FABRIC_EXPERIMENT_READY" in text, 60)
                maps = Path(f"/proc/{server.pid}/maps").read_text()
                cache_status = "compilado" if phase == "cold" else "reutilizado"
                if ("libjvm" in maps or "libjli" in maps or "/module.so" not in maps
                        or not any(f"Módulo AOT {cache_status}" in line and "(SimpleJoinMessages)" in line
                                   for line in log.read_text().splitlines())):
                    raise RuntimeError(f"Expected a native Bukkit module without Java. Log: {log}")
            if phase == "warm":
                wait_time(server, log, 1, 0, 0)
                wait_score(server, log, "leave", 1)
            with launch_client(args.client_command, port, PLAYER, folder.parent / f"{engine}-{phase}", False) as (client, client_log):
                joined = f"{PLAYER} joined the game" if engine == "fabric" else f"[+] {PLAYER}"
                wait_for(server, log, lambda text: joined in text, 75)
                if phase == "cold":
                    wait_time(server, log, 0, 0, 0)
                    set_score(server, log, "playTime", 1199)
                    wait_time(server, log, 0, 0, 1)
                    set_score(server, log, "minutes", 59)
                    set_score(server, log, "playTime", 1199)
                    wait_time(server, log, 0, 1, 0)
                    set_score(server, log, "hours", 23)
                    set_score(server, log, "minutes", 59)
                    set_score(server, log, "playTime", 1199)
                    wait_time(server, log, 1, 0, 0)
                else:
                    wait_for(client, client_log, lambda text: all(line in text for line in (
                        "HYBRID_TITLE: Welcome back!", "HYBRID_SUBTITLE: 1d 0h 0m",
                    )), 25)
                    wait_time(server, log, 1, 0, 0)
                    wait_score(server, log, "leave", None)
            if phase == "cold":
                wait_score(server, log, "leave", 1)
    print(f"{engine}: 0d 0h 1m → 0d 1h 0m → 1d 0h 0m, retained after restart", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("java", "launcher", "host", "fabric-template", "client-command", "work"):
        parser.add_argument(f"--{option}", type=lambda path: Path(path).resolve(), required=True)
    args = parser.parse_args()
    checksum(args.fabric_template / "fabric-server.jar", FABRIC_LAUNCHER_SHA256)
    args.work.mkdir()
    jpt = download_artifact("worldgen-artifacts.lock", "jpt", args.work)
    terrain = download_artifact("worldgen-artifacts.lock", "amplified-nether", args.work)
    api = download_artifact("content-artifacts.lock", "fabric-api", args.work)
    plugin = download_artifact("content-artifacts.lock", "simple-join-messages", args.work)

    fabric = args.work / "fabric"
    instance(args.fabric_template, fabric, [api, jpt])
    fabric_port = free_port()
    properties = fabric / "server.properties"
    fabric_properties(properties, fabric_port, True)
    lines = [line for line in properties.read_text().splitlines() if not line.startswith("white-list=")]
    properties.write_text("\n".join([*lines, "white-list=false", ""]))
    exercise(args, "fabric", fabric, fabric_command(args.java), fabric_port)

    native = args.work / "pumpkin"
    (native / "mods").mkdir(parents=True)
    (native / "plugins").mkdir()
    for jar in (jpt, terrain):
        shutil.copy2(jar, native / "mods")
    shutil.copy2(plugin, native / "plugins")
    native_port = free_port()
    command = [args.launcher, "run-content-aot", native, args.host, str(native_port)]
    exercise(args, "pumpkin", native, command, native_port)


if __name__ == "__main__":
    main()

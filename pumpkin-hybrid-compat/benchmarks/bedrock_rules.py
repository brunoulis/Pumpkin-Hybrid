"""Compare Flat Bedrock's original Fabric JAR against the native host."""

import argparse
from pathlib import Path
import re
import shutil
import time
from urllib.request import Request, urlopen

from dimension_mods import (
    FABRIC_LAUNCHER_SHA256, SEED, WORKSPACE, checksum, instance, load_chunk, server_ready,
)
from function_returns import pinned_jar
from tin_networks import copy_entries, fabric_command, free_port, launch, response, wait_for


LAYERS = {
    "minecraft:overworld": {-64: 256, -63: 0},
    "minecraft:the_nether": {0: 256, 1: 0, 126: 0, 127: 256},
}
COUNTS = r"Successfully filled (\d+) block|No blocks were filled"


def bedrock_counts(process, log, load):
    result = {}
    for dimension, heights in LAYERS.items():
        if load:
            load_chunk(process, log, dimension, 24, 24)
        else:
            deadline = time.monotonic() + 60
            while response(process, log, f"execute in {dimension} if loaded 24 63 24",
                           r"Test (passed|failed)")[1] != "passed":
                if time.monotonic() >= deadline:
                    raise RuntimeError(f"Expected the saved forced chunk in {dimension}. Log: {log}")
                time.sleep(.2)
        result[dimension] = {}
        for y in heights:
            command = f"execute in {dimension} run fill 16 {y} 16 31 {y} 31"
            found = response(process, log, f"{command} minecraft:barrier replace minecraft:bedrock", COUNTS)
            count = int(found[1]) if found[1] else 0
            if count:
                restored = response(process, log, f"{command} minecraft:bedrock replace minecraft:barrier", COUNTS)
                if restored[1] != str(count):
                    raise RuntimeError(f"Could not restore the sampled layer at {dimension} Y={y}. Log: {log}")
            result[dimension][y] = count
    return result


def check_run(command, directory, engine, label):
    log = directory / f"{label}.log"
    with launch(command, directory, log) as process:
        if engine == "fabric":
            server_ready(process, log)
        else:
            wait_for(process, log, lambda report: "FABRIC_EXPERIMENT_READY" in report, 60)
            maps = Path(f"/proc/{process.pid}/maps").read_text()
            startup = log.read_text()
            if ("libjvm" in maps or "libjli" in maps or "/module.so" not in maps
                    or "Módulo AOT reutilizado" not in startup or "Loaded FreshGreeting" not in startup):
                raise RuntimeError(f"Expected FreshGreeting from the native cache without Java. Log: {log}")
        counts = bedrock_counts(process, log, load=label != "reload")
    print(engine, label, counts, flush=True)
    return counts


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("java", "launcher", "host", "fabric-template", "native-template", "work"):
        parser.add_argument(f"--{option}", required=True, type=lambda path: Path(path).resolve())
    args = parser.parse_args()
    args.work.mkdir()
    checksum(args.fabric_template / "fabric-server.jar", FABRIC_LAUNCHER_SHA256)
    api = pinned_jar(args.fabric_template, "content-artifacts.lock", "fabric-api")
    _, filename, digest, url = next(
        line.split() for line in (WORKSPACE / "worldgen-artifacts.lock").read_text().splitlines()
        if line.startswith("flat-bedrock ")
    )
    jar = args.work / filename
    request = Request(url, headers={"User-Agent": "Pumpkin-Hybrid/worldgen-reference"})
    with urlopen(request, timeout=60) as source, jar.open("xb") as target:
        shutil.copyfileobj(source, target)
    checksum(jar, digest)

    warm = args.work / "warm"
    native_entries = ("pumpkin.toml", "plugins", ".aot-cache")
    copy_entries(args.native_template, warm, native_entries)
    warm_log = warm / "prepare.log"
    with launch([args.launcher, "run-content-aot", warm, args.host, str(free_port())],
                warm, warm_log) as process:
        wait_for(process, warm_log, lambda report: "FABRIC_EXPERIMENT_READY" in report, 60)

    for engine in ("fabric", "pumpkin"):
        for active in (False, True):
            label = "active" if active else "control"
            directory = args.work / f"{engine}-{label}"
            if engine == "fabric":
                instance(args.fabric_template, directory, [api, jar] if active else [api])
                path = directory / "server.properties"
                path.write_text(re.sub(r"(?m)^level-type=.*$", "level-type=minecraft:normal", path.read_text()))
                command = fabric_command(args.java)
            else:
                copy_entries(warm, directory, native_entries)
                path = directory / "pumpkin.toml"
                text = re.sub(r"(?m)^seed\s*=.*$", f'seed = "{SEED}"', path.read_text())
                path.write_text(re.sub(r"(?m)^allow_nether\s*=.*$", "allow_nether = true", text))
                (directory / "mods").mkdir()
                if active:
                    shutil.copy2(jar, directory / "mods")
                command = ["/usr/bin/env", "PATH=", args.launcher, "run-content-aot",
                           directory, args.host, str(free_port())]

            counts = check_run(command, directory, engine, label)
            if active:
                if counts != LAYERS or check_run(command, directory, engine, "reload") != counts:
                    raise RuntimeError(f"Unexpected modded layers in {directory}")
            else:
                for dimension, heights in LAYERS.items():
                    for y, expected in heights.items():
                        count = counts[dimension][y]
                        if (expected and count != expected) or (expected == 0 and not 0 < count < 256):
                            raise RuntimeError(f"Unexpected control at {dimension} Y={y} in {directory}")


if __name__ == "__main__":
    main()

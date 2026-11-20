"""Compare the original Better Craftables JAR on Fabric 26.3 and Pumpkin Hybrid."""

import argparse
from pathlib import Path
import shutil
import time

from dimension_mods import FABRIC_LAUNCHER_SHA256, checksum, instance, server_ready
from tin_networks import fabric_command, fabric_properties, free_port, launch, response, wait_for

ROOT = Path(__file__).resolve().parents[1]
FURNACES = (
    ("8 101 8", "furnace", "oak_sapling", "dead_bush", 80, "smelting:saplings"),
    ("9 101 8", "blast_furnace", "raw_gold_block", "gold_block", 800, "smelting:raw_gold_block_blast"),
)


def artifact(lockfile, role, directory):
    for line in (ROOT / lockfile).read_text().splitlines():
        entry = line.split()
        if entry and entry[0] == role:
            _, filename, digest, _ = entry
            path = directory / filename
            checksum(path, digest)
            return path
    raise RuntimeError(f"Missing {role} in {lockfile}")


def exercise(command, directory, phase, native):
    log = directory / f"{phase}.log"
    with launch(command, directory, log) as server:
        if native:
            cache = "compilado" if phase == "cold" else "reutilizado"
            wait_for(server, log, lambda report: "FABRIC_EXPERIMENT_READY" in report
                     and f"Módulo AOT {cache}" in report, 120)
            maps = Path(f"/proc/{server.pid}/maps").read_text()
            assert "libjvm" not in maps and "libjli" not in maps and "/module.so" in maps
        else:
            server_ready(server, log)

        def send(text, pattern, timeout=20):
            return response(server, log, text, pattern, timeout)

        def step(count):
            send(f"tick step {count}", r"(?i)stepp")
            time.sleep(count / 100 + .65)

        def integer(pos, name):
            return int(send(f"data get block {pos} {name}", r"block data: (\d+)s?")[1])

        if phase == "cold":
            send("forceload add 8 8", r"Marked")
        for _ in range(20):
            if send("execute if loaded 8 101 8", r"Test (passed|failed)")[1] == "passed":
                break
            time.sleep(.5)
        else:
            raise RuntimeError(f"Furnace chunk did not load. {log}")
        send("tick rate 100", r"(?i)tick rate")
        send("tick freeze", r"(?i)frozen")

        if phase == "cold":
            for pos, block, ingredient, _, duration, _ in FURNACES:
                send(f"setblock {pos} minecraft:{block}", r"Changed the block|Block placed|setblock")
                items = (f'[{{Slot:0b,id:"minecraft:{ingredient}",count:1}},'
                         '{Slot:1b,id:"minecraft:coal_block",count:2}]')
                # /data bypasses the inventory hook that initializes the timer on Fabric.
                initial_time = "" if native else f",cooking_total_time:{duration}"
                send(f"data merge block {pos} {{Items:{items}{initial_time}}}", r"Modified block data")
            step(41)
            for pos, _, _, _, duration, _ in FURNACES:
                assert integer(pos, "cooking_time_spent") == 41, log
                assert integer(pos, "cooking_total_time") == duration, log
        else:
            blast_pos = FURNACES[1][0]
            progress = integer(blast_pos, "cooking_time_spent")
            assert 41 <= progress < 799, (progress, log)
            step(799 - progress)
            assert integer(blast_pos, "cooking_time_spent") == 799, log
            inventory = send(f"data get block {blast_pos} Items", r"block data: (\[[^\r\n]*\])")
            assert "Slot: 2b" not in inventory[1] and "Slot:2b" not in inventory[1], inventory[1]
            step(1)
            for pos, _, _, result, duration, recipe in FURNACES:
                assert integer(pos, "cooking_total_time") == duration, log
                send(f'execute if data block {pos} Items[{{Slot:2b,id:"minecraft:{result}",count:1}}]',
                     r"Test passed")
                assert integer(pos, f'RecipesUsed."{recipe}"') == 1, log
        send("save-all flush", r"Saved", 45)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("java", "fabric-template", "pumpkin-template", "launcher", "host",
                   "mod-directory", "work"):
        parser.add_argument(f"--{option}", required=True, type=lambda value: Path(value).resolve())
    args = parser.parse_args()
    checksum(args.fabric_template / "fabric-server.jar", FABRIC_LAUNCHER_SHA256)
    better = artifact("worldgen-artifacts.lock", "better-craftables", args.mod_directory)
    api = artifact("content-artifacts.lock", "fabric-api", args.fabric_template)
    plugin = artifact("content-artifacts.lock", "simple-join-messages", args.pumpkin_template)
    args.work.mkdir()
    fabric = args.work / "fabric"
    instance(args.fabric_template, fabric, [better, api])
    pumpkin = args.work / "pumpkin"
    (pumpkin / "mods").mkdir(parents=True)
    (pumpkin / "plugins").mkdir()
    shutil.copy2(args.pumpkin_template / "pumpkin.toml", pumpkin)
    shutil.copy2(plugin, pumpkin / "plugins")
    for jar in (better, api):
        shutil.copy2(jar, pumpkin / "mods")

    for phase in ("cold", "warm"):
        fabric_properties(fabric / "server.properties", free_port(), True)
        exercise(fabric_command(args.java), fabric, phase, native=False)
        native = [args.launcher, "run-content-aot", pumpkin, args.host, str(free_port())]
        if phase == "warm":
            native = ["/usr/bin/env", "PATH=", *native]
        exercise(native, pumpkin, phase, native=True)
    print("Fabric y Pumpkin: 41 ticks guardados, 80 ticks para arbusto seco, "
          "800 ticks para bloque de oro y un uso persistente por receta.")


if __name__ == "__main__":
    main()

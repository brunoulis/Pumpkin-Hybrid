"""Verify published campfire and smoker recipes on Fabric 26.3 and Pumpkin Hybrid."""

import argparse
from pathlib import Path
import shutil
import time

from dimension_mods import FABRIC_LAUNCHER_SHA256, checksum, instance, server_ready
from furnace_recipes import artifact
from tin_networks import fabric_command, fabric_properties, free_port, launch, launch_client, response, wait_for

PLAYER = "Campfire_Pilot"
FIRE = "8 101 8"
SMOKER = "10 101 8"
RECIPES = (("stick", "torch", 80), ("rotten_flesh", "leather", 300), ("raw_gold", "gold_ingot", 600))
SUCCESS = r"Test passed"
NBT_RESULT = r"block data: (\d+)s?"


def place_ingredients(server, log, client_command, directory, port, native):
    with launch_client(client_command, port, PLAYER, directory, False) as (client, client_log):
        wait_for(client, client_log, lambda report: "CAMPFIRE_READY" in report, 100)
        if native:
            wait_for(client, client_log, lambda report: f"CAMPFIRE_MESSAGE [+] {PLAYER}" in report, 16)

        def send(command, pattern):
            return response(server, log, command, pattern)

        send("fill 6 100 6 11 100 12 minecraft:stone", r"Filled|filled")
        send(f"setblock {FIRE} minecraft:campfire[lit=true]", r"Changed the block|Block placed")
        send(f"setblock {SMOKER} minecraft:smoker", r"Changed the block|Block placed")
        send(f"tp {PLAYER} 8.5 101 10.5", r"Teleported")
        send("tick freeze", r"(?i)frozen")
        for slot, (ingredient, _, duration) in enumerate(RECIPES):
            identifier = f"minecraft:{ingredient}"
            send(f"item replace entity {PLAYER} hotbar.0 with {identifier}", r"Replaced|replaced")
            action = directory / "game/flight.action"
            offset = client_log.stat().st_size
            pending = action.with_suffix(".tmp")
            pending.write_text(identifier)
            pending.rename(action)
            wait_for(client, client_log, lambda report: f"CAMPFIRE_CLICK {identifier}" in report, 20, offset)
            nbt = f'Items[{{Slot:{slot}b,id:"{identifier}",count:1}}]'
            for _ in range(20):
                result = send(f"execute if data block {FIRE} {nbt}", r"Test (passed|failed)|Found no elements")
                if "Test passed" in result[0]:
                    break
                time.sleep(.15)
            else:
                raise RuntimeError(f"Campfire slot {slot} never received {identifier}. {log}")
            assert int(send(f"data get block {FIRE} CookingTotalTimes[{slot}]", NBT_RESULT)[1]) == duration


def exercise(command, directory, phase, port, client_command, native):
    log = directory / f"{phase}.log"
    with launch(command, directory, log) as server:
        if native:
            cache = "compilado" if phase == "cold" else "reutilizado"
            wait_for(server, log, lambda report: "FABRIC_EXPERIMENT_READY" in report
                     and f"Módulo AOT {cache}" in report, 100)
            maps = Path(f"/proc/{server.pid}/maps").read_text()
            assert "libjvm" not in maps and "libjli" not in maps and "/module.so" in maps
        else:
            server_ready(server, log)

        def send(text, pattern, timeout=20):
            return response(server, log, text, pattern, timeout)

        def number(pos, field):
            return int(send(f"data get block {pos} {field}", NBT_RESULT)[1])

        def step(count):
            if count > 0:
                send(f"tick step {count}", r"(?i)stepp")
                time.sleep(count / 100 + .7)

        if phase == "cold":
            send("forceload add 8 8", r"Marked")
        for _ in range(20):
            if send(f"execute if loaded {FIRE}", r"Test (passed|failed)")[1] == "passed":
                break
            time.sleep(.5)
        else:
            raise RuntimeError(f"Campfire chunk did not load. {log}")

        if phase == "cold":
            place_ingredients(server, log, client_command, directory / "client", port, native)

        send("tick rate 100", r"(?i)tick rate")
        send("tick freeze", r"(?i)frozen")
        if phase == "cold":
            # /data bypasses the inventory hook that initializes the smoker timer on Fabric.
            initial_time = "" if native else ",cooking_total_time:150"
            items = '[{Slot:0b,id:"minecraft:rotten_flesh",count:1},{Slot:1b,id:"minecraft:coal",count:1}]'
            send(f"data merge block {SMOKER} {{Items:{items}{initial_time}}}", r"Modified block data")
            step(41)
            assert number(SMOKER, "cooking_total_time") == 75, log
            assert number(SMOKER, "cooking_time_spent") == 41, log
            for slot, (_, _, _) in enumerate(RECIPES):
                assert number(FIRE, f"CookingTimes[{slot}]") == 41, log
        else:
            progress = number(FIRE, "CookingTimes[2]")
            assert 41 <= progress < 599, (progress, log)
            for slot, (ingredient, output, duration) in enumerate(RECIPES):
                if progress < duration:
                    step(duration - progress - 1)
                    nbt = f'Items[{{Slot:{slot}b,id:"minecraft:{ingredient}",count:1}}]'
                    send(f"execute if data block {FIRE} {nbt}", SUCCESS)
                    step(1)
                    progress = duration
                selector = f'@e[type=minecraft:item,nbt={{Item:{{id:"minecraft:{output}"}}}},limit=1,sort=nearest]'
                assert int(send(f"data get entity {selector} Item.count", r"entity data: (\d+)")[1]) == 1, log
            send(f'execute if data block {SMOKER} Items[{{Slot:2b,id:"minecraft:leather",count:1}}]', SUCCESS)
        send("save-all flush", r"Saved", 45)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("java", "fabric-template", "pumpkin-template", "launcher", "host",
                   "mod-directory", "client-command", "work"):
        parser.add_argument(f"--{option}", required=True, type=lambda value: Path(value).resolve())
    args = parser.parse_args()
    checksum(args.fabric_template / "fabric-server.jar", FABRIC_LAUNCHER_SHA256)
    mods = [artifact("worldgen-artifacts.lock", role, args.mod_directory)
            for role in ("rotten-to-leather", "smelting-overload")]
    mods.append(artifact("content-artifacts.lock", "fabric-api", args.fabric_template))
    plugin = artifact("content-artifacts.lock", "simple-join-messages", args.pumpkin_template)

    args.work.mkdir()
    fabric = args.work / "fabric"
    instance(args.fabric_template, fabric, mods)
    pumpkin = args.work / "pumpkin"
    (pumpkin / "mods").mkdir(parents=True)
    (pumpkin / "plugins").mkdir()
    shutil.copy2(args.pumpkin_template / "pumpkin.toml", pumpkin)
    shutil.copy2(plugin, pumpkin / "plugins")
    for jar in mods:
        shutil.copy2(jar, pumpkin / "mods")

    for phase in ("cold", "warm"):
        fabric_port = free_port()
        fabric_properties(fabric / "server.properties", fabric_port, True)
        exercise(fabric_command(args.java), fabric, phase, fabric_port, args.client_command, native=False)
        native_port = free_port()
        native = [args.launcher, "run-content-aot", pumpkin, args.host, str(native_port)]
        if phase == "warm":
            native = ["/usr/bin/env", "PATH=", *native]
        exercise(native, pumpkin, phase, native_port, args.client_command, native=True)
    print("Fabric y Pumpkin: tres ingredientes colocados desde el cliente, 41 ticks persistidos, "
          "antorcha/cuero/lingote de oro a los 80/300/600 ticks y cuero en el ahumador a los 75 ticks.")


if __name__ == "__main__":
    main()

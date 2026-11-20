"""Compare the published Martini's Cooking and Smelting JAR on Fabric and Pumpkin."""

import argparse
from pathlib import Path
import re
import shutil
import time

from dimension_mods import FABRIC_LAUNCHER_SHA256, checksum, instance, server_ready
from furnace_recipes import artifact
from tin_networks import fabric_command, fabric_properties, free_port, launch, launch_client, response, wait_for

PLAYER = "Martini_Pilot"
ROOT_DISPLAY = ('Martini´s Cooking & Smelting / green / minecraft:default | '
                'Installed "Martini´s Cooking & Smelting" datapack / green / minecraft:default')
COPPER_DISPLAY = ("Efficient way to smelt copper / green / minecraft:default | "
                  "Smelt a raw copper block / green / minecraft:default")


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

        if phase == "cold":
            send("forceload add 8 8", r"Marked")
        for _ in range(20):
            if send("execute if loaded 8 101 8", r"Test (passed|failed)")[1] == "passed":
                break
            time.sleep(.5)
        else:
            raise RuntimeError(f"Chunk did not load. {log}")

        client_dir = directory / f"client-{phase}"
        with launch_client(client_command, port, PLAYER, client_dir, False) as (client, out):
            wait_for(client, out, lambda report: "CAMPFIRE_READY" in report, 100)
            if native:
                wait_for(client, out, lambda report: f"CAMPFIRE_MESSAGE [+] {PLAYER}" in report, 16)

            def display(name, expected):
                line = wait_for(client, out, lambda report: re.search(
                    rf"ADVANCEMENT_DISPLAY d_m:{name} ([^\r\n]+)", report), 25)
                assert line[1] == expected, line[0]

            display("root2", ROOT_DISPLAY)
            if phase == "cold":
                send(f"recipe give {PLAYER} minecraft:blasting_copperraw", r"Unlocked|No new recipes|No recipes were")
            display("blasting_copper_block", COPPER_DISPLAY)
            assert int(send(f"data get entity {PLAYER} XpTotal", r"entity data: (\d+)")[1]) == 50
            if phase == "cold":
                exercise_blocks(server, log, client, out, client_dir, native)
            send("save-all flush", r"Saved", 45)


def exercise_blocks(server, log, client, client_log, client_dir, native):
    def send(text, pattern):
        return response(server, log, text, pattern)

    def wait_for_nbt(command, pattern, expected):
        deadline = time.monotonic() + 12
        while True:
            actual = send(command, pattern)[1]
            if actual == expected:
                return
            if time.monotonic() >= deadline:
                raise RuntimeError(f"{command}: expected {expected}, got {actual}. {log}")
            time.sleep(.2)

    send("fill 6 100 6 11 100 12 minecraft:stone", r"Filled|filled")
    send("setblock 8 101 8 minecraft:campfire[lit=true]", r"Changed the block|Block placed")
    send("setblock 10 101 8 minecraft:ender_chest", r"Changed the block|Block placed")
    send("setblock 11 101 8 minecraft:smoker", r"Changed the block|Block placed")
    send(f"loot give {PLAYER} mine 10 101 8 minecraft:iron_pickaxe", r"Dropped|Given")
    for item, count in (("obsidian", 8), ("ender_chest", 1)):
        send(f'execute if data entity {PLAYER} Inventory[{{id:"minecraft:{item}",count:{count}}}]', r"Test passed")
    send(f"tp {PLAYER} 8.5 101 10.5", r"Teleported")
    send("tick rate 100", r"(?i)tick rate")
    send("tick freeze", r"(?i)frozen")
    send(f"item replace entity {PLAYER} hotbar.0 with minecraft:beef", r"Replaced|replaced")
    action = client_dir / "game/flight.action"
    offset = client_log.stat().st_size
    pending = action.with_suffix(".tmp")
    pending.write_text("minecraft:beef")
    pending.rename(action)
    wait_for(client, client_log, lambda report: "CAMPFIRE_CLICK minecraft:beef" in report, 20, offset)
    for _ in range(20):
        result = send('execute if data block 8 101 8 Items[{Slot:0b,id:"minecraft:beef"}]',
                      r"Test (passed|failed)|Found no elements")
        if "Test passed" in result[0]:
            break
        time.sleep(.15)
    else:
        raise RuntimeError(f"Beef not inserted. {log}")
    assert int(send("data get block 8 101 8 CookingTotalTimes[0]", r"block data: (\d+)")[1]) == 50

    # Fabric requires an initial timer when /data bypasses the inventory hook.
    initial_time = "" if native else ",cooking_total_time:200"
    items = '[{Slot:0b,id:"minecraft:beef",count:1},{Slot:1b,id:"minecraft:coal",count:1}]'
    send(f"data merge block 11 101 8 {{Items:{items}{initial_time}}}", r"Modified block data")
    send("tick step 20", r"(?i)stepp")
    for field, expected in (("cooking_total_time", "100"), ("cooking_time_spent", "20")):
        wait_for_nbt(f"data get block 11 101 8 {field}", r"block data: (\d+)", expected)
    send("tick step 80", r"(?i)stepp")
    result = 'Items[{Slot:2b,id:"minecraft:cooked_beef",count:1}]'
    wait_for_nbt(f"execute if data block 11 101 8 {result}", r"Test (passed|failed)|Found no elements", "passed")
    recorded = send('data get block 11 101 8 RecipesUsed."minecraft:cooked_beef_from_smoking"', r"block data: (\d+)")
    assert recorded[1] == "1", log


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("java", "fabric-template", "pumpkin-template", "launcher", "host",
                   "mod-directory", "client-command", "work"):
        parser.add_argument(f"--{option}", required=True, type=lambda value: Path(value).resolve())
    args = parser.parse_args()
    checksum(args.fabric_template / "fabric-server.jar", FABRIC_LAUNCHER_SHA256)
    mod = artifact("worldgen-artifacts.lock", "martini-cooking", args.mod_directory)
    api = artifact("content-artifacts.lock", "fabric-api", args.fabric_template)
    plugin = artifact("content-artifacts.lock", "simple-join-messages", args.pumpkin_template)

    args.work.mkdir()
    fabric = args.work / "fabric"
    instance(args.fabric_template, fabric, [mod, api])
    pumpkin = args.work / "pumpkin"
    (pumpkin / "mods").mkdir(parents=True)
    (pumpkin / "plugins").mkdir()
    shutil.copy2(args.pumpkin_template / "pumpkin.toml", pumpkin)
    shutil.copy2(plugin, pumpkin / "plugins")
    for jar in (mod, api):
        shutil.copy2(jar, pumpkin / "mods")
    for phase in ("cold", "warm"):
        port = free_port()
        fabric_properties(fabric / "server.properties", port, True)
        exercise(fabric_command(args.java), fabric, phase, port, args.client_command, native=False)
        port = free_port()
        native = [args.launcher, "run-content-aot", pumpkin, args.host, str(port)]
        if phase == "warm":
            native = ["/usr/bin/env", "PATH=", *native]
        exercise(native, pumpkin, phase, port, args.client_command, native=True)
    print("Fabric y Pumpkin: dos avances con estilo y 50 puntos de experiencia persistentes, "
          "botín de cofre de Ender y recetas de res a los 50/100 ticks.")


if __name__ == "__main__":
    main()

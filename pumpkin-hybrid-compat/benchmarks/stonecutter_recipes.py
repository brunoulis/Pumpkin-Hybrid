"""Compare two published stonecutting JARs in the Java 26.3 client menu."""

import argparse
from pathlib import Path
import re
import shutil
import time

from dimension_mods import FABRIC_LAUNCHER_SHA256, checksum, instance, server_ready
from furnace_recipes import artifact
from tin_networks import fabric_command, fabric_properties, free_port, launch, launch_client, response, wait_for

PLAYER = "Cutter_Pilot"
CASES = (
    ("minecraft:cobblestone", "minecraft:smooth_stone", 1),
    ("minecraft:stripped_oak_log", "minecraft:oak_planks", 4),
    ("minecraft:smooth_stone", "minecraft:smooth_stone_slab", 2),
)


def exercise(command, directory, port, phase, client_command, native):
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

        def assert_inventory(item, count):
            query = f'execute if data entity {PLAYER} Inventory[{{id:"{item}",count:{count}}}]'
            for _ in range(20):
                match = send(query, r"Test (passed|failed)|Found no elements")
                if "Test passed" in match[0]:
                    return
                time.sleep(.2)
            raise RuntimeError(f"Expected {count} {item} in inventory. {log}")

        client_dir = directory / f"client-{phase}"
        with launch_client(client_command, port, PLAYER, client_dir, False) as (client, out):
            wait_for(client, out, lambda report: "STONECUTTER_READY" in report, 100)
            if native:
                wait_for(client, out, lambda report: f"STONECUTTER_MESSAGE [+] {PLAYER}" in report, 16)

            def act(text, marker):
                action = client_dir / "game/flight.action"
                offset = out.stat().st_size
                pending = action.with_suffix(".tmp")
                pending.write_text(text)
                pending.replace(action)
                return wait_for(client, out, lambda report: re.search(marker, report), 25, offset)

            choices = []
            if phase == "cold":
                send("fill 6 100 6 10 100 12 minecraft:stone", r"Filled|filled")
                send("setblock 8 101 8 minecraft:stonecutter", r"Changed the block|Block placed")
                send(f"tp {PLAYER} 8.5 101 10.5", r"Teleported")
                act("open", r"STONECUTTER_OPEN")
                for ingredient, result, count in CASES:
                    send(f"item replace entity {PLAYER} hotbar.0 with {ingredient}", r"Replaced|replaced")
                    act(f"insert {ingredient}", f"STONECUTTER_INSERT {ingredient}")
                    options = act(f"choose {ingredient} {result}",
                                  rf"STONECUTTER_OPTIONS {ingredient} ([^\r\n]+)")[1]
                    choices.append(options.split(","))
                    produced = act(f"take {result}", rf"STONECUTTER_TAKE {result} (\d+)")[1]
                    assert int(produced) == count, (result, produced, log)
                    assert_inventory(result, count)
            else:
                for _, result, count in CASES[1:]:
                    assert_inventory(result, count)
            send("save-all flush", r"Saved", 45)
    return choices


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("java", "fabric-template", "pumpkin-template", "launcher", "host",
                   "mod-directory", "client-command", "work"):
        parser.add_argument(f"--{option}", required=True, type=lambda value: Path(value).resolve())
    args = parser.parse_args()
    checksum(args.fabric_template / "fabric-server.jar", FABRIC_LAUNCHER_SHA256)
    mods = [artifact("worldgen-artifacts.lock", role, args.mod_directory)
            for role in ("smooth-stone-cutter", "stonecutter-solutions")]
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
        expected = exercise(fabric_command(args.java), fabric, fabric_port, phase, args.client_command, native=False)
        pumpkin_port = free_port()
        native = [args.launcher, "run-content-aot", pumpkin, args.host, str(pumpkin_port)]
        if phase == "warm":
            native = ["/usr/bin/env", "PATH=", *native]
        actual = exercise(native, pumpkin, pumpkin_port, phase, args.client_command, native=True)
        assert actual == expected, (expected, actual)
        if phase == "cold":
            print("Opciones en orden del cliente:", actual, flush=True)
    print("Fabric y Pumpkin: mismos menús, resultados y cantidades; inventario persistente.")


if __name__ == "__main__":
    main()

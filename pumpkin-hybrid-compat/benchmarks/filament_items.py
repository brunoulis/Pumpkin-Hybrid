"""Check a published Filament consumable in Fabric or the native Pumpkin host."""

import argparse
from hashlib import sha1
import json
from pathlib import Path
import re
import shutil
import time
from zipfile import ZIP_DEFLATED, ZipFile

from filament_entity import artifact, verify_delivery
from tin_networks import free_port, launch, launch_client, response, wait_for


PLAYER = "PumpkinBench"
ITEM = "backrooms:blue_almond_water"


def inspect_item(server, log, client, output, client_dir, expected_count, consume, require_baked=True):
    def query(action, pattern):
        offset = output.stat().st_size
        (client_dir / "game/flight.action").write_text(action)
        return wait_for(client, output, lambda text: re.search(pattern, text), 20, offset)

    response(server, log, f'execute if data entity {PLAYER} Inventory[{{id:"{ITEM}",count:{expected_count}}}]',
             r"Test passed")
    expected = (f"minecraft:paper {expected_count} {ITEM}", "item.backrooms.blue_almond_water",
                "nutrition=5", "saturation=6.0", "canAlwaysEat=true", "consumeSeconds=1.6",
                "animation=DRINK", "minecraft:entity.generic.drink", "Duration: 600",
                "blue_almond_water.sanity", "blue_almond_water.effects")
    until = time.monotonic() + 10
    while True:
        held = query("held", r"FILAMENT_HELD ([^\r\n]+)")[1]
        if all(value in held for value in expected):
            break
        if time.monotonic() >= until:
            raise RuntimeError(f"Unexpected item projection: {held}. Log: {output}")
        time.sleep(.1)
    baked = held.split(maxsplit=4)[3] == "true"
    if require_baked and not baked:
        raise RuntimeError(f"The item model did not bake. Log: {output}")
    print(f"{expected_count} almond water with model, translated name, food and drink (baked={baked})",
          flush=True)
    if consume:
        match = query("drink", r"FILAMENT_DRANK (\d+) (\d+)")
        count, duration = map(int, match.groups())
        if count != 1 or not 570 <= duration <= 600:
            raise RuntimeError(f"Expected one remaining and slowness near 600 ticks, got "
                               f"{count} and {duration}. Log: {output}")
        response(server, log, f'execute if data entity {PLAYER} Inventory[{{id:"{ITEM}",count:1}}]',
                 r"Test passed")
        print(f"almond water consumed, slowness {duration} ticks, client saw {count} remaining", flush=True)


def prepare(folder, aria, plugin):
    (folder / "mods").mkdir(parents=True)
    (folder / "plugins").mkdir()
    with ZipFile(aria) as original, ZipFile(folder / "mods/renamed.jar", "x", ZIP_DEFLATED) as subset:
        items = 0
        for name in original.namelist():
            if name.startswith("data/backrooms/filament/item/") and name.endswith(".json"):
                contents = original.read(name)
                if not json.loads(contents).get("behaviour"):
                    subset.writestr(name, contents)
                    items += 1
            elif not name.endswith("/") and name.startswith((
                "assets/backrooms/models/", "assets/backrooms/textures/", "assets/backrooms/lang/",
            )):
                subset.writestr(name, original.read(name))
        assert items == 30
        subset.writestr("fabric.mod.json", '{"schemaVersion":1,"id":"item_probe","version":"1.0"}')
    shutil.copy2(plugin, folder / "plugins")


def exercise(args, folder):
    port = free_port()
    command = [args.launcher, "run-content-aot", folder, args.host, str(port)]
    for phase in ("cold", "warm"):
        cold = phase == "cold"
        run = command if cold else ["/usr/bin/env", "PATH=", *command]
        log = folder / f"{phase}.log"
        with launch(run, folder, log) as server:
            cache = "compilado" if cold else "reutilizado"
            wait_for(server, log, lambda text: "FABRIC_EXPERIMENT_READY" in text
                     and f"Módulo AOT {cache}" in text, 90)
            maps = Path(f"/proc/{server.pid}/maps").read_text()
            assert "libjvm" not in maps and "libjli" not in maps and "/module.so" in maps
            digest = verify_delivery(folder, port)
            with ZipFile(folder / "filament-resource-pack.zip") as pack:
                assert sum(name.startswith("assets/backrooms/items/") for name in pack.namelist()) == 30
            client_dir = folder / f"client-{phase}"
            with launch_client(args.client_command, port, PLAYER, client_dir, False) as (client, output):
                wait_for(client, output, lambda text: "FILAMENT_CLIENT_READY" in text, 180)
                downloads = client_dir / "game/downloads"
                assert any(path.is_file() and sha1(path.read_bytes()).hexdigest() == digest
                           for path in downloads.rglob("*"))
                if cold:
                    response(server, log, f"item replace entity {PLAYER} hotbar.0 with {ITEM} 2",
                             r"Replaced|replaced")
                inspect_item(server, log, client, output, client_dir, 2 if cold else 1, consume=cold)
            response(server, log, "save-all flush", r"Saved")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("launcher", "host", "work", "client-command"):
        parser.add_argument(f"--{option}", type=lambda path: Path(path).resolve(), required=True)
    for option in ("aria-jar", "plugin-jar"):
        parser.add_argument(f"--{option}", type=lambda path: Path(path).resolve())
    args = parser.parse_args()
    args.work.mkdir()
    aria = artifact("worldgen-artifacts.lock", "aria-backrooms", args.aria_jar, args.work)
    plugin = artifact("content-artifacts.lock", "simple-join-messages", args.plugin_jar, args.work)
    folder = args.work / "pumpkin"
    prepare(folder, aria, plugin)
    exercise(args, folder)


if __name__ == "__main__":
    main()

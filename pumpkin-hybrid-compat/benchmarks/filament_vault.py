"""Exercise the original Aria Backrooms vault loot with a 26.3 Java client."""

import argparse
import json
from pathlib import Path
import re
import shutil
import time
from zipfile import ZIP_DEFLATED, ZipFile

from filament_entity import artifact, verify_delivery
from filament_items import PLAYER
from tin_networks import free_port, launch, launch_client, response, wait_for


TABLE = "data/backrooms/loot_table/vault/colony_vault.json"
BIOME_TAG = "data/backrooms/tags/worldgen/biome/level_1to5.json"
ITEMS = ('backrooms:keycard', 'backrooms:laptop')
BOOKS = '@e[type=item,x=8,y=201,z=8,distance=..6,nbt={Item:{id:"minecraft:enchanted_book"}}]'
REWARDS = '@e[type=item,x=8,y=201,z=8,distance=..6]'


def inspect_vault(server, log, client, output, client_dir, table, phase):
    def cmd(command, pattern, timeout=20):
        return response(server, log, command, pattern, timeout)

    def click():
        cmd(f"execute if entity @a[name={PLAYER},x=8.5,y=201,z=11.5,distance=..0.5]", r"Test passed")
        offset = output.stat().st_size
        (client_dir / "game/flight.action").write_text("vault")
        wait_for(client, output, lambda text: "FILAMENT_VAULT_CLICK" in text, 25, offset)

    def assert_inventory(item, count):
        cmd(f'execute if data entity {PLAYER} Inventory[{{id:"{item}",count:{count}}}]', r"Test passed")

    def assert_count(selector, count):
        deadline = time.monotonic() + 30
        while True:
            result = cmd(f"execute if entity {selector}", r"Test passed.*?Count: (\d+)|Test failed")
            if int(result[1] or 0) == count:
                return
            if time.monotonic() >= deadline:
                raise RuntimeError(f"Expected {count} entities at {selector}: {result[0]}. Log: {log}")
            time.sleep(.4)

    if phase == "cold":
        cmd("fill 4 200 4 13 200 13 minecraft:stone", r"[Ff]illed")
        cmd("fillbiome 8 201 8 11 203 11 minecraft:plains", r"(?i)biome.*set|no biome entries")
        cmd("execute if biome 8 201 8 minecraft:plains", r"Test passed")
        cmd(
            'setblock 8 201 8 minecraft:vault[facing=south,vault_state=active]'
            '{config:{loot_table:"backrooms:vault/colony_vault",key_item:{id:"backrooms:keycard",count:1}}}',
            r"Changed",
        )
        cmd("data get block 8 201 8 config.key_item.id", r"backrooms:keycard")
        cmd(f"tp {PLAYER} 8.5 201 11.5 180 0", r"Teleported")
        cmd(f"item replace entity {PLAYER} hotbar.0 with minecraft:trial_key", r"Replaced|replaced")
        time.sleep(.5)
        click()
        time.sleep(.6)
        assert_inventory("minecraft:trial_key", 1)
        assert_count(REWARDS, 0)
        cmd(f"item replace entity {PLAYER} hotbar.0 with backrooms:keycard 2", r"Replaced|replaced")
        time.sleep(.4)
        click()
        cmd("data get block 8 201 8 server_data.rewarded_players", r"\[I;")
        book_pool = next(pool for pool in table["pools"]
                         if pool.get("condition", {}).get("predicate", {}).get("biomes")
                         == "#backrooms:level_1to5")
        books = book_pool["rolls"]
        assert_count(BOOKS, books)
        assert_inventory("backrooms:keycard", 1)
        assert_count(REWARDS[:-1] + ',nbt={Item:{id:"backrooms:keycard"}}]', 1)
        for _ in range(70):
            result = cmd("execute unless block 8 201 8 minecraft:vault[vault_state=ejecting]", r"Test (passed|failed)")
            if result[1] == "passed":
                break
            time.sleep(.4)
        else:
            raise RuntimeError(f"Vault never finished ejecting. Log: {log}")
        laptop = cmd("execute if entity " + REWARDS[:-1] + ',nbt={Item:{id:"backrooms:laptop"}}]',
                     r"Test passed.*?Count: (\d+)|Test failed")
        laptops = int(laptop[1] or 0)
        assert laptops in (0, 1), laptop[0]
        allowed = {(name.removeprefix("minecraft:"), level) for entry in book_pool["entries"]
                   for fn in entry.get("modifier", []) for name, level in fn["enchantments"].items()}
        offset = log.stat().st_size
        server.stdin.write(f'execute as {BOOKS} run data get entity @s Item.components."minecraft:stored_enchantments"\n')
        server.stdin.flush()
        pattern = r'entity data: \{\s*"?(?:minecraft:)?([a-z0-9_]+)"?:\s*(\d+)\s*\}'
        wait_for(server, log, lambda text: len(re.findall(pattern, text)) >= books, 15, offset)
        found = re.findall(pattern, log.read_bytes()[offset:].decode(errors="replace"))
        assert len(found) == books and all((name, int(level)) in allowed for name, level in found), found
        print(f"wrong key rejected; keycard consumed; {books} enchanted books, one keycard, laptops={laptops}",
              flush=True)
        cmd(f"kill {REWARDS}", r"Killed")
    else:
        cmd(f"tp {PLAYER} 8.5 201 11.5 180 0", r"Teleported")

    cmd("data get block 8 201 8 server_data.rewarded_players", r"\[I;")
    click()
    time.sleep(.6)
    assert_inventory("backrooms:keycard", 1)
    assert_count(REWARDS, 0)
    print(phase, "reward history rejects repeated use", flush=True)


def prepare(folder, aria, plugin):
    (folder / "mods").mkdir(parents=True)
    (folder / "plugins").mkdir()
    with ZipFile(aria) as original, ZipFile(folder / "mods/renamed.jar", "x", ZIP_DEFLATED) as subset:
        loot = original.read(TABLE)
        subset.writestr(TABLE, loot)
        subset.writestr(BIOME_TAG, '{"values":["minecraft:plains"]}')
        for item in ITEMS:
            namespace, name = item.split(":")
            path = f"data/{namespace}/filament/item/{name}.json"
            definition = original.read(path)
            if name == "laptop":
                # Its interaction behavior is a separate, pending Filament contract.
                value = json.loads(definition)
                del value["behaviour"]
                definition = json.dumps(value)
            subset.writestr(path, definition)
            for path in (f"assets/{namespace}/models/item/{name}.json",
                         f"assets/{namespace}/textures/item/{name}.png"):
                subset.writestr(path, original.read(path))
        subset.writestr("assets/backrooms/lang/en_us.json", original.read("assets/backrooms/lang/en_us.json"))
        subset.writestr("fabric.mod.json", '{"schemaVersion":1,"id":"vault_probe","version":"1.0"}')
    shutil.copy2(plugin, folder / "plugins")
    return json.loads(loot)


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
    table = prepare(folder, aria, plugin)
    port = free_port()
    command = [args.launcher, "run-content-aot", folder, args.host, str(port)]
    for phase in ("cold", "warm"):
        run = command if phase == "cold" else ["/usr/bin/env", "PATH=", *command]
        log = folder / f"{phase}.log"
        with launch(run, folder, log) as server:
            wait_for(server, log, lambda text: "FABRIC_EXPERIMENT_READY" in text, 90)
            cache = "compilado" if phase == "cold" else "reutilizado"
            assert re.search(rf"Módulo AOT {cache}[^\r\n]*SimpleJoinMessages", log.read_text())
            maps = Path(f"/proc/{server.pid}/maps").read_text()
            assert "libjvm" not in maps and "libjli" not in maps and "/module.so" in maps
            verify_delivery(folder, port)
            if phase == "cold":
                response(server, log, "forceload add 8 8", r"Marked")
                response(server, log, "setblock 8 200 11 minecraft:smooth_stone", r"Changed")
                response(server, log, "setworldspawn 8 201 11", r"Set .*spawn")
            client_dir = folder / f"client-{phase}"
            with launch_client(args.client_command, port, PLAYER, client_dir, False) as (client, output):
                wait_for(client, output, lambda text: "FILAMENT_CLIENT_READY" in text, 180)
                inspect_vault(server, log, client, output, client_dir, table, phase)
            response(server, log, "save-all flush", r"Saved")


if __name__ == "__main__":
    main()

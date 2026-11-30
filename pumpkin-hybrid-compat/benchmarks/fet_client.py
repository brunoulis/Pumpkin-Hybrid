"""ForgeEndertech's player hooks with a real Fabric 26.3 client: Fabric vs Pumpkin.

fet_client.py fabric|pumpkin|compare <trial> <.local>; env MODS (Large Ore Deposits, ForgeEndertech,
Forge Config API Port, Fabric API), HOST_BIN, COMPAT_BIN. The trial holds client.sh and
fet-probe.jar (tests/fixtures/fet-client-probe). The client drops the held item (`ServerPlayer.drop`),
eats to the end (`ItemStack.finishUsingItem`), brushes suspicious sand (`BrushItem.onUseTick`)
and repairs a sword in an anvil (`ItemStack.isValidRepairItem`), while its inventory ticks
(`ItemStack.inventoryTick`); the server's view of each is compared.
"""
from pathlib import Path
import json, os, re, shutil, sys, time
from dimension_mods import instance, server_ready
from idle import ANSI, send, wait_for
from tin_networks import fabric_command, launch, launch_client, response, free_port

PLAYER = "PumpkinBench"
mode, root, runtime = sys.argv[1], *map(Path, sys.argv[2:])
if mode == "compare":
    f = json.loads((root / "fabric" / "result.json").read_text())
    p = json.loads((root / "pumpkin" / "result.json").read_text())
    print(f"{sum(f[k] == p.get(k) for k in f)}/{len(f)} iguales")
    for key in f:
        if f[key] != p.get(key):
            print("DIFF", key, "|", f[key], "|", p.get(key))
    sys.exit()
mods = sorted(Path(os.environ["MODS"]).glob("*.jar"))
folder = root / mode
port = free_port()
if mode == "fabric":
    instance(runtime / "filament-entity.8GniT5/fabric-1yy1pvzc/server", folder, mods)
    properties = folder / "server.properties"
    text = re.sub(r"(?m)^server-port=.*$", f"server-port={port}", properties.read_text())
    text = re.sub(r"(?m)^difficulty=.*$", "difficulty=peaceful", text)
    properties.write_text(re.sub(r"(?m)^max-tick-time=.*$", "max-tick-time=-1", text))
    command = fabric_command(runtime / "java25/bin/java")
else:
    (folder / "mods").mkdir(parents=True); (folder / "plugins").mkdir()
    for jar in mods: shutil.copy2(jar, folder / "mods")
    (folder / "pumpkin.toml").write_text('seed = "20261119"\n')
    command = [os.environ["COMPAT_BIN"], "run-content-aot", folder, os.environ["HOST_BIN"], str(port)]

result = {}
log = folder / "cold.log"
with launch(command, folder, log) as server:
    if mode == "fabric":
        server_ready(server, log)
    else:
        wait_for(server, log, lambda r: "FABRIC_EXPERIMENT_READY" in r, 300)
    cmd = lambda line, pattern: ANSI.sub("", response(server, log, line, pattern, 60).group(0)).strip()
    client_dir = folder / "client"
    with launch_client(root / "client.sh", port, PLAYER, client_dir, False) as (client, output):
        wait_for(client, output, lambda t: "FET_READY" in t, 300)
        time.sleep(3)

        def act(request, pattern, timeout=60):
            offset = output.stat().st_size
            (client_dir / "game/fet.action").write_text(request)
            try:
                wait_for(client, output, lambda t: re.search(pattern, t), timeout, offset)
            except RuntimeError:
                return None
            found = re.search(pattern, output.read_bytes()[offset:].decode(errors="replace"))
            return found and found[0]

        def slot(n):
            return cmd(f"data get entity {PLAYER} Inventory[{{Slot:{n}b}}]", r"(has the following|Found no)[^\r\n]*")

        def items():
            # Only those by the player: generation elsewhere also drops items.
            return cmd("execute if entity @e[type=item,x=0.5,y=120,z=0.5,distance=..8]", r"Test (passed|failed)[^\r\n]*")

        send(server, f"gamemode survival {PLAYER}")
        send(server, "forceload add 0 0")
        time.sleep(10)
        cmd("fill -3 118 -3 3 119 3 minecraft:stone", r"[Ff]illed[^\r\n]*")
        cmd("setblock 0 120 2 minecraft:anvil", r"(Changed the block|Block placed)[^\r\n]*")
        cmd("setblock 0 119 -1 minecraft:suspicious_sand", r"(Changed the block|Block placed)[^\r\n]*")
        send(server, "time set noon")
        send(server, "kill @e[type=item]")
        send(server, f"clear {PLAYER}")
        # Facing north and down, at the sand in front.
        send(server, f"tp {PLAYER} 0.5 120 0.5 180 60")
        time.sleep(4)

        send(server, f"item replace entity {PLAYER} hotbar.0 with minecraft:bread 5")
        time.sleep(1.5)
        result["drop"] = {"client": act("drop", r"FET_DROPPED"), "held": (time.sleep(2), slot(0))[1], "items": items()}

        send(server, "kill @e[type=item]")
        send(server, f"item replace entity {PLAYER} hotbar.0 with minecraft:golden_apple 2")
        time.sleep(1.5)
        result["eat"] = {"client": act("eat", r"FET_ATE \S+"), "held": (time.sleep(2), slot(0))[1]}

        send(server, f"xp set {PLAYER} 10 levels")
        send(server, f"item replace entity {PLAYER} hotbar.0 with minecraft:iron_sword[minecraft:damage=200]")
        send(server, f"item replace entity {PLAYER} hotbar.1 with minecraft:iron_ingot")
        time.sleep(1.5)
        result["repair"] = {"client": act("repair 0 120 2", r"FET_ANVIL [^\r\n]+", 90)}
        send(server, f"item replace entity {PLAYER} hotbar.0 with minecraft:brush")
        time.sleep(1.5)
        result["brush"] = {
            "client": act("brush 0 119 -1", r"FET_BRUSHED \S+", 90),
            "block": cmd("execute if block 0 119 -1 minecraft:sand", r"Test (passed|failed)[^\r\n]*"),
            "held": slot(0),
        }

        print(mode, json.dumps(result, indent=1), flush=True)
        send(server, "forceload remove all")
        response(server, log, "save-all flush", r"Saved the game|Completed save", 90)
        time.sleep(3)
    send(server, "stop")
    server.wait(timeout=600)
(folder / "result.json").write_text(json.dumps(result, indent=1))

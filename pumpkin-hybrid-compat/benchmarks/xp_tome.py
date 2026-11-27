"""XP Tome with a real Fabric 26.3 client: Fabric vs Pumpkin, over two starts.

xp_tome.py fabric|pumpkin|compare <trial> <.local>; env MODS (fabric-api, Forge Config API Port,
XP Tome), HOST_BIN, COMPAT_BIN. The trial holds client.sh and tome-probe.jar
(tests/fixtures/xp-tome-client-probe). The client stores and retrieves experience with tomes of
each component, turns an old XP book into a tome and renames a tome and a book in an anvil; the
second start reads what the first saved and uses a tome again.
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

# Tomes the cold start uses: (step, components, sneaking, experience before).
TOMES = [
    ("store_all", "", True, "30 levels"),
    ("retrieve_all", None, False, None),
    ("store_previous_points", "[xpbook:store_until_previous_level={}]", True, "12 levels+5"),
    ("store_previous_level", None, True, None),
    ("retrieve_next", "[xpbook:stored_xp=500,xpbook:retrieve_until_next_level={},xpbook:retrieval_percentage=0.5d]", False, "3 levels"),
    ("retrieve_next_again", None, False, None),
    ("store_capped", "[xpbook:max_xp=50]", True, "30 levels"),
    ("retrieve_half", "[xpbook:stored_xp=301,xpbook:retrieval_percentage=0.5d]", False, "0 levels"),
    ("retrieve_orbs", "[xpbook:stored_xp=100,xpbook:retrieve_xp_orbs={}]", False, "0 levels"),
    ("full_tome", "[xpbook:stored_xp=1395]", True, "10 levels"),
    ("old_book", "xp_book[minecraft:damage=395]", False, "0 levels"),
]


def run(phase, result):
    log = folder / f"{phase}.log"
    argv = ["/usr/bin/env", "PATH=", *command] if phase == "warm" else command
    with launch(argv, folder, log) as server:
        if mode == "fabric":
            server_ready(server, log)
        else:
            wait_for(server, log, lambda r: "FABRIC_EXPERIMENT_READY" in r, 300)
        cmd = lambda line, pattern: ANSI.sub("", response(server, log, line, pattern, 60).group(0)).strip()
        client_dir = folder / f"client-{phase}"
        with launch_client(root / "client.sh", port, PLAYER, client_dir, False) as (client, output):
            wait_for(client, output, lambda t: "TOME_READY" in t, 300)
            time.sleep(3)

            def act(request, pattern, timeout=40):
                offset = output.stat().st_size
                (client_dir / "game/tome.action").write_text(request)
                try:
                    wait_for(client, output, lambda t: re.search(pattern, t), timeout, offset)
                except RuntimeError:
                    return None
                return re.search(pattern, output.read_bytes()[offset:].decode(errors="replace"))

            def held():
                return cmd(f"data get entity {PLAYER} Inventory[{{Slot:0b}}]",
                           r"(has the following|Found no)[^\r\n]*")

            def experience():
                levels = cmd(f"xp query {PLAYER} levels", r"has \d+ experience levels")
                points = cmd(f"xp query {PLAYER} points", r"has \d+ experience points")
                return [levels, points]

            def record(step):
                result[f"{phase}_{step}"] = {"held": held(), "xp": experience()}
                print(mode, phase, step, result[f"{phase}_{step}"], flush=True)

            if phase == "cold":
                # The platform first: a player teleported over nothing falls.
                send(server, f"gamemode survival {PLAYER}")
                send(server, "forceload add 0 0")
                time.sleep(10)
                cmd("fill -3 119 -3 3 119 3 minecraft:stone", r"[Ff]illed[^\r\n]*")
                cmd("setblock 0 120 2 minecraft:anvil", r"(Changed the block|Block placed)[^\r\n]*")
                send(server, "time set noon")
                send(server, f"tp {PLAYER} 0.5 120 0.5 0 0")
                time.sleep(4)
                for step, tome, sneaking, before in TOMES:
                    if before is not None:
                        levels, _, points = before.partition("+")
                        send(server, f"xp set {PLAYER} 0 points")
                        send(server, f"xp set {PLAYER} {levels}")
                        if points:
                            send(server, f"xp add {PLAYER} {points} points")
                    if tome is not None:
                        item = tome if tome.startswith("xp_book") else "xp_tome" + tome
                        send(server, f"item replace entity {PLAYER} hotbar.0 with xpbook:{item}")
                    time.sleep(1.5)
                    used = act("sneak_use" if sneaking else "use", r"TOME_SNEAK_DONE" if sneaking else r"TOME_USED (\S+)")
                    time.sleep(4 if step == "retrieve_orbs" else 1.5)
                    record(step)
                    if not sneaking:
                        result[f"{phase}_{step}"]["client"] = used and used[1]
                # The anvil: the tome's result is emptied, a book's is not.
                for step, item in (("anvil_tome", "xpbook:xp_tome[xpbook:stored_xp=7]"), ("anvil_book", "minecraft:book")):
                    send(server, f"xp set {PLAYER} 5 levels")
                    send(server, f"item replace entity {PLAYER} hotbar.0 with {item}")
                    time.sleep(1.5)
                    found = act("anvil 0 120 2 renamed", r"TOME_ANVIL ([^\r\n]+)", 60)
                    time.sleep(1.5)
                    result[f"{phase}_{step}"] = {"anvil": found and found[1], "held": held()}
                    print(mode, phase, step, result[f"{phase}_{step}"], flush=True)
                send(server, f"xp set {PLAYER} 0 points")
                send(server, f"xp set {PLAYER} 20 levels")
                send(server, f"item replace entity {PLAYER} hotbar.0 with xpbook:xp_tome[xpbook:stored_xp=77]")
                time.sleep(2)
                record("saved")
            else:
                record("rejoin")
                act("sneak_use", r"TOME_SNEAK_DONE")
                time.sleep(1.5)
                record("store")
                act("use", r"TOME_USED (\S+)")
                time.sleep(1.5)
                record("retrieve")
            send(server, "forceload remove all")
            response(server, log, "save-all flush", r"Saved the game|Completed save", 90)
            time.sleep(3)
        # The save on stop writes every loaded chunk, which on a busy disk takes minutes.
        send(server, "stop")
        server.wait(timeout=600)


result = {}
run("cold", result)
run("warm", result)
(folder / "result.json").write_text(json.dumps(result, indent=1))

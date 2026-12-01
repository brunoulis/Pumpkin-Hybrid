"""Gravestone (henkelmax, NeoForge): what its DeferredRegisters add, from the console, on a
NeoForge 26.3.0.113 server vs Pumpkin.

gravestone.py neoforge|pumpkin|compare <trial> <.local>; env MODS (Gravestone), NEOFORGE, HOST_BIN,
COMPAT_BIN. The console places its block in each facing, reads the block and its block entity,
summons its items and its ghost entity, and breaks the block to see what drops.
"""
from pathlib import Path
import json, os, re, shutil, sys, time
from idle import ANSI, send, wait_for
from tin_networks import launch, response, free_port

mode, root, runtime = sys.argv[1], *map(Path, sys.argv[2:])
# `compare` reads the reference and Pumpkin's runs: env REF (neoforge or forge) and SIDE
# (pumpkin, or pumpkin-forge for a Forge instance).
if mode == "compare":
    n = json.loads((root / os.environ.get("REF", "neoforge") / "result.json").read_text())
    p = json.loads((root / os.environ.get("SIDE", "pumpkin") / "result.json").read_text())
    print(f"{sum(n[k] == p.get(k) for k in n)}/{len(n)} iguales")
    for key in n:
        if n[key] != p.get(key):
            print("DIFF", key, "|", n[key], "|", p.get(key))
    sys.exit()
mods = sorted(Path(os.environ["MODS"]).glob("*.jar"))
# Pumpkin's instance declares env PUMPKIN_LOADER (neoforge, or forge in `pumpkin-forge`).
loader = os.environ.get("PUMPKIN_LOADER", "neoforge")
folder = root / (mode if mode != "pumpkin" or loader == "neoforge" else f"pumpkin-{loader}")
port = free_port()
(folder / "mods").mkdir(parents=True)
for jar in mods:
    shutil.copy2(jar, folder / "mods")
if mode in ("neoforge", "forge"):
    server_dir = Path(os.environ["NEOFORGE" if mode == "neoforge" else "FORGE"])
    (folder / "libraries").symlink_to(server_dir / "libraries")
    # Forge's arguments start its shim JAR from the server's folder.
    for jar in server_dir.glob("*-shim.jar"):
        (folder / jar.name).symlink_to(jar)
    (folder / "eula.txt").write_text("eula=true\n")
    (folder / "server.properties").write_text(
        f"server-port={port}\nonline-mode=false\ndifficulty=peaceful\nspawn-protection=0\n"
        "level-seed=20261119\nmax-tick-time=-1\npause-when-empty-seconds=-1\nwhite-list=false\nenforce-whitelist=false\n")
    args = next(server_dir.glob("libraries/net/neoforged/neoforge/*/unix_args.txt" if mode == "neoforge"
                                else "libraries/net/minecraftforge/forge/*/unix_args.txt"))
    command = [str(runtime / "java25/bin/java"), "-Xmx2G", f"@{args.relative_to(server_dir)}", "nogui"]
else:
    (folder / "plugins").mkdir()
    (folder / "pumpkin.toml").write_text(f'seed = "20261119"\n\n[mods]\nloader = "{loader}"\n')
    command = [os.environ["COMPAT_BIN"], "run-content-aot", folder, os.environ["HOST_BIN"], str(port)]

result = {}
log = folder / "cold.log"
with launch(command, folder, log) as server:
    if mode in ("neoforge", "forge"):
        wait_for(server, log, lambda r: "Done (" in r and "For help, type" in r, 300)
    else:
        wait_for(server, log, lambda r: "FABRIC_EXPERIMENT_READY" in r, 300)
    cmd = lambda line, pattern: ANSI.sub("", response(server, log, line, pattern, 60).group(0)).strip()
    tail = lambda text: text.split(": ", 1)[-1] if text.startswith(("[", "System")) else text
    time.sleep(5)
    send(server, "forceload add 0 0")
    time.sleep(5)
    cmd("fill -3 99 -3 9 99 9 minecraft:stone", r"[Ff]illed[^\r\n]*")
    for x, facing in enumerate(("north", "south", "east", "west")):
        result[f"place {facing}"] = cmd(f"setblock {2 * x} 100 0 gravestone:gravestone[facing={facing}]",
                                        r"(Changed the block|Could not set|Unknown|Invalid|Incorrect)[^\r\n]*")
    result["is grave"] = cmd("execute if block 2 100 0 gravestone:gravestone[facing=south]", r"Test (passed|failed)[^\r\n]*")
    result["block entity"] = cmd("data get block 0 100 0", r"(has the following|is not a block entity|Unknown)[^\r\n]*")
    for x, name in ((4, "gravestone"), (7, "obituary")):
        result[f"summon {name}"] = cmd(
            f'summon minecraft:item {x} 101 4 {{Item:{{id:"gravestone:{name}",count:1}},NoGravity:1b,PickupDelay:32767}}',
            r"(Summoned|Unable|Invalid|Unknown|Expected)[^\r\n]*")
        time.sleep(1)
        result[name] = cmd(f"data get entity @e[type=item,x={x},y=101,z=4,distance=..2,limit=1] Item",
                           r"(has the following|Found no|No entity)[^\r\n]*")
    result["ghost"] = cmd("summon gravestone:player_ghost 8 100 8 {NoAI:1b}", r"(Summoned|Unable|Invalid|Unknown)[^\r\n]*")
    send(server, "kill @e[type=item]")
    time.sleep(1)
    result["break"] = cmd("setblock 0 100 0 minecraft:air destroy", r"(Changed the block|Could not set)[^\r\n]*")
    time.sleep(2)
    result["drops"] = cmd("execute if entity @e[type=item,x=0,y=100,z=0,distance=..3]", r"Test (passed|failed)[^\r\n]*")
    send(server, "forceload remove all")
    time.sleep(2)
    send(server, "stop")
    server.wait(timeout=600)
print(mode, json.dumps(result, indent=1), flush=True)
(folder / "result.json").write_text(json.dumps(result, indent=1))

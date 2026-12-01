"""Starter Kit (Serilum, NeoForge) with the pinned Collective and a real Fabric 26.3 client:
a NeoForge 26.3.0.113 server vs Pumpkin.

starter_kit.py neoforge|forge|pumpkin|compare <trial> <.local>; env MODS (Collective and Starter Kit),
NEOFORGE (an installed NeoForge server), HOST_BIN, COMPAT_BIN. The trial holds client.sh and
fet-probe.jar (tests/fixtures/fet-client-probe). A new player joins and gets the kit; the console
reads the inventory, runs `/starterkit`, kills the player, who respawns, and reads it again. Also
the files the mods write.
"""
from pathlib import Path
import hashlib, json, os, re, shutil, sys, time
from idle import ANSI, send, wait_for
from tin_networks import launch, launch_client, response, free_port

PLAYER = "PumpkinBench"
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
    client_dir = folder / "client"
    with launch_client(root / "client.sh", port, PLAYER, client_dir, False) as (client, output):
        wait_for(client, output, lambda t: "FET_READY" in t, 300)
        time.sleep(8)

        def act(request, pattern, timeout=60):
            offset = output.stat().st_size
            (client_dir / "game/fet.action").write_text(request)
            try:
                wait_for(client, output, lambda t: re.search(pattern, t), timeout, offset)
            except RuntimeError:
                return None
            found = re.search(pattern, output.read_bytes()[offset:].decode(errors="replace"))
            return found and found[0]

        def inventory():
            items = cmd(f"data get entity {PLAYER} Inventory", r"(has the following|Found no)[^\r\n]*")
            gear = cmd(f"data get entity {PLAYER} equipment", r"(has the following|Found no)[^\r\n]*")
            return {"items": items.split(" entity data: ", 1)[-1], "equipment": gear.split(" entity data: ", 1)[-1]}

        result["first join"] = inventory()
        result["usage"] = cmd("starterkit", r"[^\r\n:]*(Starter Kit|Unknown command)[^\r\n]*")
        send(server, f"clear {PLAYER}")
        time.sleep(2)
        send(server, f"kill {PLAYER}")
        time.sleep(3)
        result["respawn"] = act("respawn", r"FET_RESPAWNED")
        time.sleep(5)
        result["after respawn"] = inventory()
    time.sleep(3)
    send(server, "stop")
    server.wait(timeout=600)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()[:16]


result["files"] = {
    str(path.relative_to(folder)): digest(path)
    for path in sorted((folder / "config").rglob("*"))
    if path.is_file() and ("serilum" in str(path) or "starterkit" in str(path))
}
print(mode, json.dumps(result, indent=1), flush=True)
(folder / "result.json").write_text(json.dumps(result, indent=1))

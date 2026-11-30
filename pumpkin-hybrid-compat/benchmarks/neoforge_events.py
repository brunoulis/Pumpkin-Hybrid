"""NeoForge's game events with a real Fabric 26.3 client: a NeoForge 26.3.0.113 server vs Pumpkin.

neoforge_events.py neoforge|pumpkin|compare <trial> <.local>; env MODS (the event probe JAR,
tests/fixtures/neoforge-event-probe), NEOFORGE (an installed NeoForge server), HOST_BIN, COMPAT_BIN.
The trial holds client.sh and fet-probe.jar (tests/fixtures/fet-client-probe). A creative player
breaks a gold block, which the probe cancels, and a stone block; the console places a redstone
block and kills the player, who respawns. `/eventprobe` answers the events the probe saw,
and the log the level unloads and the logout as the server stops.
"""
from pathlib import Path
import json, os, re, shutil, sys, time
from idle import ANSI, send, wait_for
from tin_networks import launch, launch_client, response, free_port

PLAYER = "PumpkinBench"
mode, root, runtime = sys.argv[1], *map(Path, sys.argv[2:])
if mode == "compare":
    n = json.loads((root / "neoforge" / "result.json").read_text())
    p = json.loads((root / "pumpkin" / "result.json").read_text())
    print(f"{sum(n[k] == p.get(k) for k in n)}/{len(n)} iguales")
    for key in n:
        if n[key] != p.get(key):
            print("DIFF", key, "|", n[key], "|", p.get(key))
    sys.exit()
mods = sorted(Path(os.environ["MODS"]).glob("*.jar"))
folder = root / mode
port = free_port()
(folder / "mods").mkdir(parents=True)
for jar in mods:
    shutil.copy2(jar, folder / "mods")
if mode == "neoforge":
    server_dir = Path(os.environ["NEOFORGE"])
    (folder / "libraries").symlink_to(server_dir / "libraries")
    (folder / "eula.txt").write_text("eula=true\n")
    (folder / "server.properties").write_text(
        f"server-port={port}\nonline-mode=false\ndifficulty=peaceful\nspawn-protection=0\n"
        "level-seed=20261119\nmax-tick-time=-1\nwhite-list=false\nenforce-whitelist=false\n")
    args = next(server_dir.glob("libraries/net/neoforged/neoforge/*/unix_args.txt"))
    command = [str(runtime / "java25/bin/java"), "-Xmx2G", f"@{args.relative_to(server_dir)}", "nogui"]
else:
    (folder / "plugins").mkdir()
    (folder / "pumpkin.toml").write_text('seed = "20261119"\n\n[mods]\nloader = "neoforge"\n')
    command = [os.environ["COMPAT_BIN"], "run-content-aot", folder, os.environ["HOST_BIN"], str(port)]

result = {}
log = folder / "cold.log"
with launch(command, folder, log) as server:
    if mode == "neoforge":
        wait_for(server, log, lambda r: "Done (" in r and "For help, type" in r, 300)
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

        def block(x, y, z, kind):
            return cmd(f"execute if block {x} {y} {z} minecraft:{kind}", r"Test (passed|failed)[^\r\n]*")

        send(server, f"op {PLAYER}")
        send(server, f"gamemode creative {PLAYER}")
        send(server, "forceload add 0 0")
        time.sleep(10)
        cmd("fill -2 149 -2 6 149 6 minecraft:glass", r"[Ff]illed[^\r\n]*")
        cmd("setblock 2 150 2 minecraft:gold_block", r"(Changed the block|Block placed)[^\r\n]*")
        cmd("setblock 4 150 4 minecraft:stone", r"(Changed the block|Block placed)[^\r\n]*")
        # Facing south and down, between the two blocks.
        send(server, f"tp {PLAYER} 3.5 150 0.5 0 45")
        time.sleep(4)
        result["break gold"] = {"client": act("break 2 150 2", r"FET_BROKE \S+"), "block": block(2, 150, 2, "gold_block")}
        result["break stone"] = {"client": act("break 4 150 4", r"FET_BROKE \S+"), "block": block(4, 150, 4, "air")}
        cmd("setblock 6 150 0 minecraft:redstone_block", r"(Changed the block|Block placed)[^\r\n]*")
        send(server, f"kill {PLAYER}")
        time.sleep(3)
        result["respawn"] = act("respawn", r"FET_RESPAWNED")
        time.sleep(3)
        result["events"] = cmd("eventprobe", r"EVENTPROBE [^\r\n]*")
        send(server, "forceload remove all")
    # The client is gone: the server logs the logout.
    time.sleep(3)
    send(server, "stop")
    server.wait(timeout=600)
text = ANSI.sub("", log.read_text(errors="replace"))
result["logout"] = re.findall(r"EVENTPROBE logout \S+", text)
result["unloads"] = len(re.findall(r"EVENTPROBE unload", text))
print(mode, json.dumps(result, indent=1), flush=True)
(folder / "result.json").write_text(json.dumps(result, indent=1))

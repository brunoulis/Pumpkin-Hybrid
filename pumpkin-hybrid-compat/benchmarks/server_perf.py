"""Resources of a Java server and of Pumpkin with the same content: startup time, memory and CPU
idle and with one Fabric 26.3 client standing still, and `tick query`.

server_perf.py paper|neoforge|pumpkin <trial> <.local> <scenario> <round>; env PLUGINS (plugin JARs)
or MODS (NeoForge JARs), TICKS (Pumpkin: the wasm-tick-recorder plugin), PAPER, PAPER_JAR, NEOFORGE, HOST_BIN, COMPAT_BIN. The trial holds
client.sh (any client that prints FET_READY once in the world). Both sides use view and
simulation distances of 5, creative mode, env DIFFICULTY (default peaceful) and seed 20261119. Pumpkin's run is the
second start of its folder, with the compiled modules in its cache. Writes
<trial>/<server>-<scenario>-<round>/result.json.
"""
from pathlib import Path
import json, os, re, shutil, subprocess, sys, time
from idle import ANSI, cpu_ticks, send, wait_for
from tin_networks import launch, launch_client, free_port

PLAYER = "PumpkinBench"
mode, root, runtime, scenario, round_ = sys.argv[1], Path(sys.argv[2]), Path(sys.argv[3]), sys.argv[4], sys.argv[5]
folder = root / f"{mode}-{scenario}-{round_}"
folder.mkdir(parents=True)
port = free_port()
java = str(runtime / "java25/bin/java")
DIFFICULTY = os.environ.get("DIFFICULTY", "peaceful")
properties = (f"server-port={port}\nonline-mode=false\ndifficulty={DIFFICULTY}\nspawn-protection=0\n"
              "level-seed=20261119\nmax-tick-time=-1\npause-when-empty-seconds=-1\nwhite-list=false\n"
              "enforce-whitelist=false\ngamemode=creative\nview-distance=5\nsimulation-distance=5\n")
loader = "neoforge" if os.environ.get("MODS") else "fabric"
if mode == "paper":
    (folder / "plugins").mkdir()
    for jar in sorted(Path(os.environ.get("PLUGINS", "/nonexistent")).glob("*.jar")):
        shutil.copy2(jar, folder / "plugins")
    paper = Path(os.environ["PAPER"])
    for entry in ("libraries", "versions", "cache"):
        (folder / entry).symlink_to(paper / entry)
    (folder / "eula.txt").write_text("eula=true\n")
    (folder / "server.properties").write_text(properties)
    command = [java, "-Xmx2G", "-Dterminal.ansi=false", "-jar", os.environ["PAPER_JAR"], "--nogui"]
    ready = lambda r: "Done (" in r and "For help, type" in r
elif mode == "neoforge":
    (folder / "mods").mkdir()
    for jar in sorted(Path(os.environ.get("MODS", "/nonexistent")).glob("*.jar")):
        shutil.copy2(jar, folder / "mods")
    server_dir = Path(os.environ["NEOFORGE"])
    (folder / "libraries").symlink_to(server_dir / "libraries")
    (folder / "eula.txt").write_text("eula=true\n")
    (folder / "server.properties").write_text(properties)
    args = next(server_dir.glob("libraries/net/neoforged/neoforge/*/unix_args.txt"))
    command = [java, "-Xmx2G", f"@{args.relative_to(server_dir)}", "nogui"]
    ready = lambda r: "Done (" in r and "For help, type" in r
else:
    (folder / "plugins").mkdir()
    (folder / "mods").mkdir()
    for jar in sorted(Path(os.environ.get("PLUGINS", "/nonexistent")).glob("*.jar")):
        shutil.copy2(jar, folder / "plugins")
    for jar in sorted(Path(os.environ.get("MODS", "/nonexistent")).glob("*.jar")):
        shutil.copy2(jar, folder / "mods")
    # TICKS=<wasm-tick-recorder .wasm> logs every tick's duration (unsigned, so no signature check).
    if os.environ.get("TICKS"):
        shutil.copy2(os.environ["TICKS"], folder / "plugins")
    (folder / "pumpkin.toml").write_text(
        f'seed = "20261119"\ndefault_gamemode = "Creative"\n\n[mods]\nloader = "{loader}"\n'
        "\n[networking.java]\nview_distance = 5\nsimulation_distance = 5\n"
        + ("\n[plugins]\nverify_signatures = false\n" if os.environ.get("TICKS") else ""))
    command = [os.environ["COMPAT_BIN"], "run-content-aot", folder, os.environ["HOST_BIN"], str(port)]
    ready = lambda r: "FABRIC_EXPERIMENT_READY" in r


def tree(pid):
    pids = [pid]
    for p in pids:
        for task in Path(f"/proc/{p}/task").iterdir():
            try:
                pids += [int(c) for c in (task / "children").read_text().split()]
            except OSError:
                pass
    return pids


def sample(server, seconds):
    """Median RSS (MiB) of the server's process tree and its CPU as % of one core."""
    pids = tree(server.pid)
    rss = []
    cpu0 = sum(cpu_ticks(p) for p in pids)
    start = time.monotonic()
    for second in range(1, seconds + 1):
        time.sleep(max(0, start + second - time.monotonic()))
        rss.append(sum(int(re.search(r"VmRSS:\s+(\d+)", Path(f"/proc/{p}/status").read_text())[1]) for p in pids))
    cpu = (sum(cpu_ticks(p) for p in pids) - cpu0) / os.sysconf("SC_CLK_TCK")
    return round(sorted(rss)[len(rss) // 2] / 1024, 1), round(100 * cpu / (time.monotonic() - start), 1)


def ticks(server, log):
    offset = log.stat().st_size
    send(server, "tick query")
    time.sleep(3)
    text = ANSI.sub("", log.read_bytes()[offset:].decode(errors="replace"))
    found = {}
    for key, pattern in (("mspt", r"(?:Average time per tick|tick)[^\d]*([\d.,]+)\s*ms"),
                         ("p50", r"P50:\s*([\d.,]+)"), ("p95", r"P95:\s*([\d.,]+)"), ("p99", r"P99:\s*([\d.,]+)")):
        match = re.search(pattern, text, re.I)
        found[key] = float(match[1].replace(",", ".")) if match else None
    found["text"] = " / ".join(line.split("]: ")[-1].strip() for line in text.splitlines() if line.strip())[:300]
    return found


result = {}
# Pumpkin compiles its modules on the first start; the measured start reuses them.
starts = ["prime", "measure"] if mode == "pumpkin" else ["measure"]
for phase in starts:
    log = folder / f"{phase}.log"
    began = time.monotonic()
    with launch(command, folder, log) as server:
        wait_for(server, log, ready, 600)
        if mode == "pumpkin":
            # Pumpkin creates the world at Normal whatever `default_difficulty` says.
            send(server, f"difficulty {DIFFICULTY}")
        if phase == "measure":
            result["startup_s"] = round(time.monotonic() - began, 1)
            time.sleep(10)
            result["idle_rss_mib"], result["idle_cpu"] = sample(server, 20)
            with launch_client(root / "client.sh", port, PLAYER, folder / "client", False) as (client, output):
                wait_for(client, output, lambda t: "FET_READY" in t, 300)
                # The chunks around the player generate meanwhile.
                time.sleep(int(os.environ.get("SETTLE", "20")))
                result["rss_mib"], result["cpu"] = sample(server, 30)
                result.update(ticks(server, log))
        send(server, "stop")
        server.wait(timeout=300)
print(mode, scenario, round_, json.dumps(result), flush=True)
(folder / "result.json").write_text(json.dumps(result, indent=1))

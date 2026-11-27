"""XP Tome's data component types: Fabric 26.3 vs Pumpkin, server only, over two starts, with
tests/fixtures/mod-components-probe (its six types without its items).

mod_components.py fabric|pumpkin|compare <trial> <.local>; env MODS, HOST_BIN, COMPAT_BIN. The first
start summons books with the components (and refused ones) and reads them; the second reads the
saved items again.
"""
from pathlib import Path
import json, os, re, shutil, sys, time
from dimension_mods import instance, server_ready
from idle import ANSI, send
from tin_networks import fabric_command, launch, response, wait_for, free_port

mode, root, runtime = sys.argv[1], *map(Path, sys.argv[2:])
if mode == "compare":
    f = json.loads((root / "fabric" / "result.json").read_text())
    for phase in ("cold", "warm"):
        path = root / "pumpkin" / f"result-{phase}.json"
        if not path.exists():
            continue
        p = json.loads(path.read_text())
        print(phase, f"{sum(f[k] == p.get(k) for k in f)}/{len(f)} iguales")
        for key in f:
            if f[key] != p.get(key):
                print("DIFF", phase, key, "|", f[key], "|", p.get(key))
    sys.exit()
mods = sorted(Path(os.environ["MODS"]).glob("*.jar"))
folder = root / mode
port = free_port()
if mode == "fabric":
    instance(runtime / "filament-entity.8GniT5/fabric-1yy1pvzc/server", folder, mods)
    properties = folder / "server.properties"
    properties.write_text(re.sub(r"(?m)^server-port=.*$", f"server-port={port}", properties.read_text()))
    command = fabric_command(runtime / "java25/bin/java")
else:
    (folder / "mods").mkdir(parents=True); (folder / "plugins").mkdir()
    for jar in mods: shutil.copy2(jar, folder / "mods")
    (folder / "pumpkin.toml").write_text('seed = "20261119"\n')
    command = [os.environ["COMPAT_BIN"], "run-content-aot", folder, os.environ["HOST_BIN"], str(port)]

BOOKS = {
    "all": '"xpbook:stored_xp":5,"xpbook:max_xp":100,"xpbook:retrieval_percentage":0.5d,'
           '"xpbook:retrieve_xp_orbs":{},"xpbook:retrieve_until_next_level":{},"xpbook:store_until_previous_level":{}',
    "negative": '"xpbook:stored_xp":-1',
    "text": '"xpbook:max_xp":"abc"',
    "range": '"xpbook:retrieval_percentage":2.0d',
    "unknown": '"xpbook:nope":1',
}


def start(phase, step, body):
    log = folder / f"{phase}-{step}.log"
    argv = ["/usr/bin/env", "PATH=", *command] if phase == "warm" else command
    with launch(argv, folder, log) as server:
        if mode == "fabric":
            server_ready(server, log)
        else:
            wait_for(server, log, lambda r: "FABRIC_EXPERIMENT_READY" in r, 300)
        cmd = lambda line, pattern=r"^.*$": ANSI.sub("", response(server, log, line, pattern, 60).group(0)).strip()
        body(cmd)
        if mode == "pumpkin":
            response(server, log, "save-all flush", r"Saved|save", 60)


def run(phase):
    result = {}

    def summon(cmd):
        cmd("forceload add 0 0", r"[Mm]arked[^\r\n]*")
        time.sleep(10)
        for i, (name, components) in enumerate(BOOKS.items()):
            nbt = (f'{{Item:{{id:"minecraft:book",count:1,components:{{{components}}}}},'
                   f'NoGravity:1b,Age:-32768s,PickupDelay:32767s,Tags:["{name}"]}}')
            result[f"summon_{name}"] = re.sub(r"[0-9a-f]{8}-[0-9a-f-]{27}", "<uuid>", cmd(
                f"summon item {i * 2 + 0.5} 100 0.5 {nbt}", r"(Summoned|Unable)[^\r\n]*"))
        for name in BOOKS:
            result[f"read_{name}"] = cmd(f"data get entity @e[type=item,tag={name},limit=1] Item",
                                         r"(has the following|No entity|found)[^\r\n]*")
        if mode == "fabric":
            cmd("save-all flush", r"Saved[^\r\n]*")

    def reread(cmd):
        cmd("forceload add 0 0", r"[Mm]arked[^\r\n]*|[Nn]o chunks were[^\r\n]*")
        time.sleep(10)
        for name in BOOKS:
            result[f"saved_{name}"] = cmd(f"data get entity @e[type=item,tag={name},limit=1] Item",
                                          r"(has the following|No entity|found)[^\r\n]*")
        (folder / (f"result-{phase}.json" if mode == "pumpkin" else "result.json")).write_text(json.dumps(result, indent=1))

    for step, body in (("summon", summon), ("reread", reread)):
        try:
            start(phase, step, body)
        except RuntimeError as e:  # Fabric hangs saving on shutdown; the step's work is done
            if step == "reread" and not (folder / ("result.json" if mode == "fabric" else f"result-{phase}.json")).exists():
                raise
            print("ignored after", step, ":", e, flush=True)
            time.sleep(5)


for phase in (["cold", "warm"] if mode == "pumpkin" else ["cold"]):
    run(phase)
    if phase == "cold" and mode == "pumpkin":
        shutil.rmtree(folder / "world", ignore_errors=True)

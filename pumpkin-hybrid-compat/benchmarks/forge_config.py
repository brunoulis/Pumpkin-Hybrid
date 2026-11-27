"""Forge Config API Port's xptome.toml: Fabric 26.3 vs Pumpkin, one start per case.

config.py fabric|pumpkin <trial> <.local>; env MODS, HOST_BIN, COMPAT_BIN. Each case starts from
the file the case sets (none for `fresh`), and keeps the file the server leaves.
"""
from pathlib import Path
import os, re, shutil, sys, time
from dimension_mods import instance, server_ready
from tin_networks import fabric_command, launch, wait_for, free_port
from idle import send

mode, root, runtime = sys.argv[1], *map(Path, sys.argv[2:])
if mode == "compare":
    f, p = root / "fabric" / "files", root / "pumpkin" / "files"
    names = sorted({x.name for x in f.iterdir()} | {x.name for x in p.iterdir()})
    same = 0
    for name in names:
        a = (f / name).read_bytes() if (f / name).exists() else None
        b = (p / name).read_bytes() if (p / name).exists() else None
        if a == b:
            same += 1
        else:
            print("DIFF", name, a and a[:300], "|", b and b[:300])
    print(f"{same}/{len(names)} iguales")
    sys.exit()
mods = sorted(Path(os.environ["MODS"]).glob("*.jar"))
CASES = {
    "fresh": None,
    "valid": ("max_xp = 1395", "max_xp = 100"),
    "range": ("max_xp = 1395", "max_xp = 0"),
    "missing": ("retrieve_xp_orbs = false\n", ""),
    "text": ("retrieval_percentage = 1.0", 'retrieval_percentage = "abc"'),
    "comment": ("#The maximum amount", "#Edited: the maximum amount"),
    "extra": ("\tmax_xp = 1395\n", "\tmax_xp = 1395\n\tunknown_key = 7\n"),
    "broken": ("max_xp = 1395", "max_xp = = 1395"),
    "trailing": ("max_xp = 1395", "max_xp = 1395 # a note"),
}
out = root / mode / "files"
out.mkdir(parents=True, exist_ok=True)
for case, change in CASES.items():
    folder = root / mode / case
    port = free_port()
    if mode == "fabric":
        instance(runtime / "filament-entity.8GniT5/fabric-1yy1pvzc/server", folder, mods)
        p = folder / "server.properties"
        p.write_text(re.sub(r"(?m)^server-port=.*$", f"server-port={port}", p.read_text()))
        command = fabric_command(runtime / "java25/bin/java")
    else:
        (folder / "mods").mkdir(parents=True); (folder / "plugins").mkdir()
        for jar in mods: shutil.copy2(jar, folder / "mods")
        (folder / "pumpkin.toml").write_text('seed = "20261119"\n')
        command = [os.environ["COMPAT_BIN"], "run-content-aot", folder, os.environ["HOST_BIN"], str(port)]
    config = folder / "config" / "xptome.toml"
    if change:
        config.parent.mkdir(parents=True, exist_ok=True)
        fresh = (root / "fabric" / "files" / "fresh.toml").read_text()
        assert change[0] in fresh, change
        config.write_text(fresh.replace(change[0], change[1], 1))
        (out / f"{case}.before.toml").write_text(config.read_text())
    log = folder / "server.log"
    try:
        with launch(command, folder, log) as server:
            if mode == "fabric":
                server_ready(server, log)
            else:
                wait_for(server, log, lambda r: "FABRIC_EXPERIMENT_READY" in r, 300)
            time.sleep(3)
            send(server, "stop")
            server.wait(120)
    except Exception as e:  # Fabric may hang stopping; the file is written at startup
        print(case, "ignored:", e, flush=True)
    shutil.copy2(config, out / f"{case}.toml") if config.exists() else print(case, "no file")
    for backup in sorted((folder / "config").glob("*.bak")):
        shutil.copy2(backup, out / f"{case}.{backup.name}")
    text = log.read_text(errors="replace")
    values = [line[line.index("FCAPPROBE"):] for line in text.splitlines() if "FCAPPROBE" in line]
    (out / f"{case}.values").write_text("\n".join(values) + "\n")
    print(case, "done", flush=True)

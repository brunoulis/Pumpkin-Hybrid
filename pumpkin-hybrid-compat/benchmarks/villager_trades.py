"""Compare villager offers seen by a real 26.3 client in Fabric and Pumpkin (same seed, same order)."""
from pathlib import Path
import json, os, re, shutil, sys, time
from dimension_mods import instance, server_ready
from idle import ANSI, send
from tin_networks import fabric_command, launch, launch_client, response, wait_for, free_port

PLAYER = "PumpkinBench"
mode, root, runtime = sys.argv[1], *map(Path, sys.argv[2:])
suffix = os.environ.get("SUFFIX", "")
mods = sorted(Path(os.environ["MODS"]).glob("*.jar"))
VILLAGERS = os.environ.get("VILLAGERS") and os.environ["VILLAGERS"] or ("armorer:1 butcher:1 cartographer:1 cleric:1 farmer:1 fisherman:1 fletcher:1 leatherworker:1 librarian:1 mason:1 shepherd:1 toolsmith:1 weaponsmith:1 cartographer:2 librarian:3")
VILLAGERS = VILLAGERS.split()
def unordered_enchantments(offers):
    """Vanilla keeps enchantments in an identity-hashed map, so their order changes per JVM run."""
    def sort(match):
        return "enchantments={" + ", ".join(sorted(re.split(r", (?=Reference\{)", match[1]))) + "}"
    # `Potion` has no toString, so its identity hash differs per JVM run too.
    return [re.sub(r"Potion@[0-9a-f]+", "Potion", re.sub(r"enchantments=\{(.*?\}=>\d+)\}", sort, offer)) for offer in offers]
if mode == "compare":
    f, p = ({key: unordered_enchantments(value) for key, value in json.loads((root / (side + suffix) / "result.json").read_text()).items()}
            for side in ("fabric", "pumpkin"))
    same = 0
    for key in f:
        ok = f[key] == p.get(key)
        same += ok
        print("SAME" if ok else "DIFF", key)
        if not ok:
            print("  fabric :", *f[key], sep="\n    ")
            print("  pumpkin:", *(p.get(key) or ["<none>"]), sep="\n    ")
    print(f"{same} of {len(f)} villagers match")
    sys.exit()
folder = root / (mode + suffix)
port = free_port()
if mode == "fabric":
    instance(runtime / "filament-entity.8GniT5/fabric-1yy1pvzc/server", folder, mods)
    properties = folder / "server.properties"
    text = properties.read_text().replace("generate-structures=false", "generate-structures=true")
    text = re.sub(r"(?m)^level-type=.*$", "level-type=minecraft\\:normal", text)
    properties.write_text(re.sub(r"(?m)^server-port=.*$", f"server-port={port}", text))
    command = fabric_command(runtime / "java25/bin/java")
else:
    (folder / "mods").mkdir(parents=True); (folder / "plugins").mkdir()
    for jar in mods: shutil.copy2(jar, folder / "mods")
    (folder / "pumpkin.toml").write_text('seed = "20261119"\n')
    command = [os.environ.get("COMPAT_BIN", runtime / "compat-target/debug/pumpkin-hybrid-compat"), "run-content-aot", folder,
               os.environ.get("HOST_BIN", runtime / "pumpkin-target/debug/cooking-pot-world-test"), str(port)]

def run(phase):
    log = folder / f"{phase}.log"
    argv = ["/usr/bin/env", "PATH=", *command] if phase == "warm" else command
    result = {}
    with launch(argv, folder, log) as server:
        if mode == "fabric":
            server_ready(server, log)
        else:
            wait_for(server, log, lambda r: "FABRIC_EXPERIMENT_READY" in r, 300)
        cmd = lambda line, pattern=r"^.*$": ANSI.sub("", response(server, log, line, pattern, 60).group(0)).strip()
        cmd("forceload add 0 0 15 15", r"[Mm]arked|already|chunk")
        time.sleep(15)
        cmd("fill 0 199 0 15 199 15 minecraft:stone", r"[Ss]uccessfully|filled|No blocks")
        client_dir = folder / f"client-{phase}"
        with launch_client(root / "client.sh", port, PLAYER, client_dir, False) as (client, output):
            wait_for(client, output, lambda t: "TRADE_READY" in t, 240)
            cmd(f"gamemode creative {PLAYER}", r"[Ss]et|mode")
            for index, spec in enumerate(VILLAGERS):
                profession, level, *tags = spec.split(":")
                x = 2 + (index % 6) * 2
                z = 2 + (index // 6) * 4
                tag_list = f'Tags:["t{index}"{"".join(f',"{tag}"' for tag in tags)}]'
                if profession == "wandering_trader":
                    cmd(f'summon minecraft:wandering_trader {x}.5 200 {z}.5 {{NoAI:1b,Invulnerable:1b,{tag_list}}}', r"[Ss]ummoned")
                else:
                    cmd(f'summon minecraft:villager {x}.5 200 {z}.5 {{NoAI:1b,Invulnerable:1b,{tag_list},'
                        f'VillagerData:{{profession:"minecraft:{profession}",level:{level},type:"minecraft:plains"}}}}',
                        r"[Ss]ummoned")
                cmd(f"tp {PLAYER} {x}.5 200 {z + 1}.8 180 20", r"[Tt]eleported")
                time.sleep(1.5)
                offset = output.stat().st_size
                (client_dir / "game/flight.action").write_text("trade")
                wait_for(client, output, lambda t: "TRADE_DONE" in t, 120, offset)
                text = output.read_bytes()[offset:].decode(errors="replace")
                result[f"{index}:{spec}"] = re.findall(r"TRADE_OFFER (.*)", text) + re.findall(r"TRADE_DONE (.*)", text)
                cmd(f"kill @e[tag=t{index}]", r"[Kk]illed")
                time.sleep(0.5)
        print(mode, phase, json.dumps(result, indent=1), flush=True)
    return result

results = {}
for phase in (["cold", "warm"] if mode == "pumpkin" else ["cold"]):
    results[phase] = run(phase)
    if mode == "pumpkin" and phase == "cold":
        shutil.rmtree(folder / "world")  # warm run: same seed, fresh world, cached AOT module
(folder / "result.json").write_text(json.dumps(results["cold"]))

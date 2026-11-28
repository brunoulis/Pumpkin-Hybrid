"""Formations structures: Fabric 26.3 vs Pumpkin, block by block around structure starts.

formations.py fabric|pumpkin|changed <trial> <.local>; env MODS, SUFFIX, STARTS ("x,z;..." block
positions, as `locate` gives them), DIMENSION (default overworld), RADIUS (chunks around each start), and for `changed`
VANILLA (suffix of a Fabric run without the mod) and REPORT (vanilla's blocks.json from
`net.minecraft.data.Main --reports`, for the default properties Fabric leaves out). Force-loads
the squares, saves, and reads every block state; trees and plants, which Pumpkin decorates in
parallel, stay out, and random ticks are off. Pumpkin starts twice (cold, then warm from an empty world). `changed` counts
the blocks the mod changes in Fabric and how many Pumpkin has the same.
formations.py strip <in.jar> <out.jar> writes a content pack with no processors and no code.
"""
import gzip, io, struct, zlib
import nbtlib, lz4.block
from collections import Counter
from pathlib import Path
import json, os, re, shutil, sys, time
from dimension_mods import instance, server_ready
from idle import send
from tin_networks import fabric_command, launch, response, wait_for, free_port


def java_lz4(data):
    stream, out = io.BytesIO(data), bytearray()
    while magic := stream.read(8):
        token, packed, raw, _ = struct.unpack("<BIII", stream.read(13))
        if not raw:
            break
        chunk = stream.read(packed)
        out.extend(chunk if token >> 4 == 1 else lz4.block.decompress(chunk, uncompressed_size=raw))
    return bytes(out)


DIMENSION = os.environ.get("DIMENSION", "overworld")


def region_chunk(world, x, z):
    name = f"r.{x // 32}.{z // 32}.mca"
    path = next((p for p in (world / f"dimensions/minecraft/{DIMENSION}/region" / name, world / "region" / name) if p.is_file()), None)
    if path is None:
        return None
    with path.open("rb") as stream:
        stream.seek(4 * ((x % 32) + 32 * (z % 32)))
        offset = int.from_bytes(stream.read(3), "big")
        if not offset:
            return None
        stream.seek(offset * 4096)
        length = int.from_bytes(stream.read(4), "big")
        kind, data = stream.read(1)[0], stream.read(length - 1)
    raw = {1: gzip.decompress, 2: zlib.decompress, 3: lambda b: b, 4: java_lz4}[kind](data)
    return nbtlib.File.parse(io.BytesIO(raw))


def state_name(entry):
    if isinstance(entry, str):
        return str(entry)
    name = entry.get("id", entry.get("Name", entry.get("")))
    props = entry.get("properties", entry.get("Properties", {}))
    return str(name) + ("[" + ",".join(f"{k}={props[k]}" for k in sorted(props)) + "]" if props else "")


SKIP = re.compile(r"log|leaves|wood|vine|grass|fern|flower|bush|dandelion|poppy|tulip|daisy|orchid|allium|bluet|cornflower|lily|rose|peony|lilac|sunflower|mushroom|sugar_cane|kelp|seagrass|pumpkin|melon|berry|cactus|dead_bush|moss|azalea|petals|leaf_litter|cocoa|snow$|bamboo|propagule|roots|dripleaf|spore")
if sys.argv[1] == "strip":
    import zipfile
    with zipfile.ZipFile(sys.argv[2]) as jar, zipfile.ZipFile(sys.argv[3], "w", zipfile.ZIP_DEFLATED) as out:
        for name in jar.namelist():
            data = jar.read(name)
            if name.endswith((".class", ".mixins.json")) or name.startswith("META-INF/"):
                continue
            if name == "fabric.mod.json":
                meta = json.loads(data)
                for key in ("entrypoints", "mixins"):
                    meta.pop(key, None)
                data = json.dumps(meta).encode()
            elif "/worldgen/template_pool/" in name and name.endswith(".json"):
                pool = json.loads(data)
                for entry in pool["elements"]:
                    entry["element"]["processors"] = "minecraft:empty"
                data = json.dumps(pool).encode()
            out.writestr(name, data)
    sys.exit()
mode, root, runtime = sys.argv[1], Path(sys.argv[2]), Path(sys.argv[3])
suffix = os.environ.get("SUFFIX", "")
starts = [tuple(map(int, s.split(","))) for s in os.environ["STARTS"].split(";")]
radius = int(os.environ.get("RADIUS", "1"))
chunks = sorted({(x // 16 + dx, z // 16 + dz) for x, z in starts for dx in range(-radius, radius + 1) for dz in range(-radius, radius + 1)})


def blocks(world, cx, cz):
    chunk = region_chunk(world, cx, cz)
    if chunk is None:
        return None
    found = {}
    for section in chunk["sections"]:
        states = section.get("block_states")
        if not states:
            continue
        palette = [state_name(p) for p in states["palette"]]
        data = states.get("data")
        bits = max(4, (len(palette) - 1).bit_length())
        per_long = 64 // bits
        for index in range(4096):
            value = 0 if data is None else (int(data[index // per_long]) & (2**64 - 1)) >> ((index % per_long) * bits) & ((1 << bits) - 1)
            name = palette[value]
            if name != "minecraft:air" and not SKIP.search(name.split("[")[0]):
                found[f"{cx * 16 + index % 16},{int(section['Y']) * 16 + index // 256},{cz * 16 + index // 16 % 16}"] = name
    return found


_REPORT = json.loads(Path(os.environ["REPORT"]).read_text()) if "REPORT" in os.environ else {}
DEFAULTS = {name: next(st for st in b["states"] if st.get("default")).get("properties", {}) for name, b in _REPORT.items()}


def canonical(state):
    """A state with every property, filling the defaults Fabric leaves out of palettes."""
    if state is None:
        return None
    name, _, rest = state.partition("[")
    props = dict(DEFAULTS.get(name, {}))
    props.update(p.split("=", 1) for p in rest.rstrip("]").split(",") if p)
    return name + ("[" + ",".join(f"{k}={props[k]}" for k in sorted(props)) + "]" if props else "")


if mode == "changed":
    vanilla = json.loads((root / f"fabric-{os.environ['VANILLA']}" / "blocks-cold.json").read_text())
    fabric = json.loads((root / f"fabric{suffix}" / "blocks-cold.json").read_text())
    for phase in ("cold", "warm"):
        pumpkin = json.loads((root / f"pumpkin{suffix}" / f"blocks-{phase}.json").read_text())
        kinds, changed, equal = Counter(), 0, 0
        for key in fabric:
            a, b, c = fabric[key] or {}, pumpkin[key] or {}, vanilla[key] or {}
            for pos in set(a) | set(c):
                if canonical(a.get(pos)) == canonical(c.get(pos)):
                    continue
                changed += 1
                if canonical(a.get(pos)) == canonical(b.get(pos)):
                    equal += 1
                else:
                    kinds[(str(a.get(pos)).split("[")[0], str(b.get(pos)).split("[")[0])] += 1
        print(f"{phase}: {equal}/{changed} of the blocks the mod changes are equal", kinds.most_common(14))
    sys.exit()

mods = sorted(Path(os.environ["MODS"]).glob("*.jar"))
folder = root / (mode + suffix)
shutil.rmtree(folder, ignore_errors=True)
if mode == "fabric":
    instance(runtime / "filament-entity.8GniT5/fabric-1yy1pvzc/server", folder, mods)
    props = folder / "server.properties"
    text = re.sub(r"(?m)^level-type=.*$", r"level-type=minecraft\\:normal", props.read_text())
    # Flushing many chunks trips the watchdog.
    text = re.sub(r"(?m)^max-tick-time=.*$", "max-tick-time=-1", text)
    props.write_text(text.replace("generate-structures=false", "generate-structures=true"))
    command = fabric_command(runtime / "java25/bin/java")
else:
    (folder / "mods").mkdir(parents=True); (folder / "plugins").mkdir()
    for jar in mods:
        shutil.copy2(jar, folder / "mods")
    (folder / "pumpkin.toml").write_text('seed = "20261119"\n[networking.java]\nview_distance = 2\nsimulation_distance = 2\n')
    command = [os.environ["COMPAT_BIN"], "run-content-aot", folder, os.environ["HOST_BIN"], str(free_port())]
for phase in (["cold", "warm"] if mode == "pumpkin" else ["cold"]):
    log = folder / f"{phase}.log"
    try:
        with launch(command, folder, log) as server:
            if mode == "fabric":
                server_ready(server, log)
            else:
                wait_for(server, log, lambda r: "FABRIC_EXPERIMENT_READY" in r, 300)
            # No random ticks: crops, farmland and saplings stay as generation left them.
            send(server, "gamerule random_tick_speed 0")
            time.sleep(1)
            for x, z in chunks:
                response(server, log, f"execute in minecraft:{DIMENSION} run forceload add {x * 16} {z * 16}", r"(Marked|Added|already)", 600)
            for x, z in chunks:
                for _ in range(480):
                    if response(server, log, f"execute in minecraft:{DIMENSION} if loaded {x * 16} 64 {z * 16}", r"Test (passed|failed)", 30)[1] == "passed":
                        break
                    time.sleep(0.5)
                else:
                    raise RuntimeError(f"chunk {x},{z} did not load")
            time.sleep(30)  # Pumpkin generates force-loaded chunks in the background
            if mode == "fabric":
                response(server, log, "save-all flush", r"Saved the game", 600)
            else:
                send(server, "save-all flush")
                time.sleep(15)
    except RuntimeError as error:
        if mode != "fabric" or "Saved the game" not in log.read_text(errors="replace"):
            raise
        print("ignored:", error, flush=True)
    world = folder / "world"
    result = {f"{x},{z}": blocks(world, x, z) for x, z in chunks}
    (folder / f"blocks-{phase}.json").write_text(json.dumps(result))
    print(mode, phase, sum(len(v or {}) for v in result.values()), "blocks", flush=True)
    if mode == "pumpkin" and phase == "cold":
        shutil.rmtree(world)

"""Flat Savanna: the terrain surface Fabric 26.3 and Pumpkin generate, column by column.

flat_savanna.py fabric|pumpkin|compare <trial> <.local>; env MODS (jar dir, may be empty), SUFFIX,
CENTER ("cx,cz" chunk), RADIUS (chunks), COMPAT_BIN and HOST_BIN for Pumpkin, BASELINE (compare:
suffix of a run without the mod, to count the columns the mod changes). Pumpkin starts twice (cold,
then warm with a fresh world and the cached module and config); each start writes
heights-<phase>.json. The surface is the highest block of the noise terrain (stone, dirt, sand,
water...), so trees and plants, which Pumpkin decorates in parallel, stay out. Also records whether
each chunk's centre is in a savanna. For seed 20261119 the savannas are at CENTER -3,-4.
"""
import gzip, io, struct, zlib
import nbtlib, lz4.block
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


def region_chunk(world, x, z):
    name = f"r.{x // 32}.{z // 32}.mca"
    path = next((p for p in (world / "dimensions/minecraft/overworld/region" / name, world / "region" / name) if p.is_file()), None)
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


TERRAIN = re.compile(r"^minecraft:(stone|deepslate|granite|diorite|andesite|tuff|dirt|coarse_dirt|grass_block|podzol|sand|red_sand|sandstone|red_sandstone|gravel|water|lava|clay|calcite|snow_block|powder_snow|ice|packed_ice|mud|mycelium|bedrock|.*terracotta|.*_ore)$")


def heights(world, cx, cz):
    chunk = region_chunk(world, cx, cz)
    if chunk is None:
        return None
    top = {}
    for section in sorted(chunk["sections"], key=lambda s: int(s["Y"])):
        states = section.get("block_states")
        if not states:
            continue
        palette = [state_name(p).split("[")[0] for p in states["palette"]]
        data = states.get("data")
        bits = max(4, (len(palette) - 1).bit_length())
        per_long = 64 // bits
        for index in range(4096):
            if data is None:
                value = 0
            else:
                word = int(data[index // per_long]) & (2**64 - 1)
                value = (word >> ((index % per_long) * bits)) & ((1 << bits) - 1)
            name = palette[value]
            if TERRAIN.match(name):
                key = f"{cx * 16 + index % 16},{cz * 16 + index // 16 % 16}"
                top[key] = [int(section["Y"]) * 16 + index // 256, name]
    return top


mode, root, runtime = sys.argv[1], Path(sys.argv[2]), Path(sys.argv[3])
suffix = os.environ.get("SUFFIX", "")
cx, cz = map(int, os.environ.get("CENTER", "0,0").split(","))
radius = int(os.environ.get("RADIUS", "2"))
area = [(cx + dx, cz + dz) for dx in range(-radius, radius + 1) for dz in range(-radius, radius + 1)]
if mode == "compare":
    sides = [("fabric", "cold"), ("pumpkin", "cold"), ("pumpkin", "warm")]
    data = {s: json.loads((root / f"{s[0]}{suffix}" / f"heights-{s[1]}.json").read_text()) for s in sides}
    base = data[sides[0]]
    for side in sides[1:]:
        other = data[side]
        total = same = surface = 0
        worst = []
        for chunk, columns in base["heights"].items():
            theirs = other["heights"].get(chunk) or {}
            for column, (y, name) in columns.items():
                total += 1
                got = theirs.get(column)
                same += got == [y, name]
                surface += got is not None and got[0] == y
                if got != [y, name] and len(worst) < 8:
                    worst.append((column, [y, name], got))
        biomes = sum(base["biomes"][k] == other["biomes"].get(k) for k in base["biomes"])
        print(f"{side[0]} {side[1]}: height {surface}/{total}, height+block {same}/{total}, biomes {biomes}/{len(base['biomes'])}", worst)
    if os.environ.get("BASELINE"):
        vanilla = json.loads((root / f"fabric-{os.environ['BASELINE']}" / "heights-cold.json").read_text())["heights"]
        changed = [(chunk, column) for chunk, columns in base["heights"].items()
                   for column, (y, _) in columns.items() if vanilla[chunk][column][0] != y]
        pumpkin = data[("pumpkin", "cold")]["heights"]
        kept = sum((pumpkin[chunk].get(column) or [None])[0] == base["heights"][chunk][column][0] for chunk, column in changed)
        print(f"the mod changes {len(changed)} columns in Fabric; Pumpkin cold has the same height in {kept}")
    sys.exit()

mods = sorted(Path(os.environ["MODS"]).glob("*.jar")) if os.environ.get("MODS") else []
folder = root / (mode + suffix)
shutil.rmtree(folder, ignore_errors=True)
if mode == "fabric":
    instance(runtime / "filament-entity.8GniT5/fabric-1yy1pvzc/server", folder, mods)
    props = folder / "server.properties"
    text = re.sub(r"(?m)^level-type=.*$", r"level-type=minecraft\\:normal", props.read_text())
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
            x0, z0 = (cx - radius) * 16, (cz - radius) * 16
            x1, z1 = (cx + radius) * 16 + 15, (cz + radius) * 16 + 15
            response(server, log, f"forceload add {x0} {z0} {x1} {z1}", r"(Marked|Added|already)", 60)
            for x, z in area:
                for _ in range(240):
                    if response(server, log, f"execute if loaded {x * 16} 64 {z * 16}", r"Test (passed|failed)", 30)[1] == "passed":
                        break
                    time.sleep(0.5)
                else:
                    raise RuntimeError(f"chunk {x},{z} did not load")
            time.sleep(20)  # Pumpkin generates force-loaded chunks in the background
            biomes = {}
            for x, z in area:
                line = f"execute if biome {x * 16 + 8} 64 {z * 16 + 8} #minecraft:is_savanna"
                biomes[f"{x},{z}"] = response(server, log, line, r"Test (passed|failed)", 30)[1]
            send(server, "save-all flush")
            time.sleep(15)
    except RuntimeError as error:
        # Fabric's own stop save can outlast the stop timeout; the flush above already saved.
        if mode != "fabric" or "Saved the game" not in log.read_text(errors="replace"):
            raise
        print("ignored:", error, flush=True)
    world = folder / "world"
    result = {"heights": {f"{x},{z}": heights(world, x, z) for x, z in area}, "biomes": biomes}
    (folder / f"heights-{phase}.json").write_text(json.dumps(result))
    print(mode, phase, {k: (len(v) if v is not None else None) for k, v in result["heights"].items()}, flush=True)
    if mode == "pumpkin" and phase == "cold":
        shutil.rmtree(world)

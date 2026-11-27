"""End cities: Fabric 26.3 vs Pumpkin, server only, block by block.

end_cities.py fabric|pumpkin|compare <trial> <.local>; env HOST_BIN, MODS and FABRIC_CODE (optional;
with COMPAT_BIN the mods go through the profile, `run-content-aot`, the warm start without PATH),
ORIGINS ("x,z;x,z", where each `locate` starts), AREAS ("x,z;..." squares compared even
without a city), RADIUS (chunks), REPORT (vanilla's blocks.json from
`net.minecraft.data.Main --reports`). Locates the nearest city to each origin in Fabric, force-loads
a square of chunks around it in both servers (Pumpkin twice, from an empty world), saves, and
compares every block state; the outer ring of chunks only for city blocks, since its decoration
depends on chunks that were never generated.
"""
from pathlib import Path
from collections import Counter
import gzip, io, json, os, re, shutil, struct, sys, time, zlib
import lz4.block
import nbtlib
from dimension_mods import instance, server_ready
from idle import ANSI
from tin_networks import fabric_command, launch, response, wait_for, free_port

mode, root, runtime = sys.argv[1], *map(Path, sys.argv[2:])
RADIUS = int(os.environ.get("RADIUS", "5"))
END = "minecraft:the_end"
# Fabric writes a default state without properties; vanilla's block report gives the defaults.
_REPORT = json.loads(Path(os.environ["REPORT"]).read_text()) if "REPORT" in os.environ else {}
DEFAULTS = {name: tuple(sorted(next(st for st in b["states"] if st.get("default")).get("properties", {}).items()))
            for name, b in _REPORT.items()}
# A wall block whose support is in the next chunk survives in vanilla only if that chunk placed its
# part of the city first: Fabric keeps or drops it depending on which chunks are loaded.
BEHIND = {"north": (0, 1), "south": (0, -1), "west": (1, 0), "east": (-1, 0)}


def order_dependent(k, b):
    facing = dict(b[1]).get("facing") if b else None
    if not (b and facing in BEHIND and ("wall_" in b[0] or b[0] == "minecraft:ladder")):
        return False
    dx, dz = BEHIND[facing]
    return ((k[0] + dx) >> 4, (k[2] + dz) >> 4) != (k[0] >> 4, k[2] >> 4)


CITY = {"minecraft:purpur_block", "minecraft:purpur_pillar", "minecraft:purpur_stairs",
        "minecraft:purpur_slab", "minecraft:end_stone_bricks", "minecraft:end_rod",
        "minecraft:chest", "minecraft:magenta_stained_glass", "minecraft:ender_chest",
        "minecraft:magenta_wall_banner", "minecraft:ladder", "minecraft:brewing_stand", "minecraft:dragon_wall_head"}


def java_lz4(data):
    stream=io.BytesIO(data)
    decoded=bytearray()
    while True:
        magic=stream.read(8)
        if not magic:
            return decoded
        assert magic==b"LZ4Block",magic
        token,packed,raw,checksum=struct.unpack("<BIII",stream.read(13))
        if not raw:
            assert packed==0 and checksum==0
            return decoded
        chunk=stream.read(packed)
        decoded.extend(chunk if token>>4==1 else lz4.block.decompress(chunk, uncompressed_size=raw))

def region_chunk(root, x, z, dimension):
    region_name = f"r.{x//32}.{z//32}.mca"
    region = next((path for path in [
        root/"dimensions"/dimension.replace(":","/")/"region"/region_name,
    ] if path.is_file()), None)
    if region is None:
        return None
    with region.open("rb") as stream:
        stream.seek(4*((x%32)+32*(z%32)))
        offset=int.from_bytes(stream.read(3),"big")
        if not offset:
            return None
        stream.seek(offset*4096)
        length=int.from_bytes(stream.read(4),"big")
        kind,data=stream.read(1)[0],stream.read(length-1)
    compress={1:gzip.decompress,2:zlib.decompress,3:lambda x:x,4:java_lz4}
    if kind not in compress:
        raise ValueError(f"{region}: unsupported compression {kind}")
    return nbtlib.File.parse(io.BytesIO(compress[kind](data)))


def at(palette, data, index, minimum):
    if data is None:
        return palette[0]
    bits=max(minimum,(len(palette)-1).bit_length()); stride=64//bits
    key=(int(data[index//stride]) >> (bits*(index%stride))) & ((1<<bits)-1)
    return palette[key]


def blocks(world, cx0, cz0, reach=RADIUS):
    out, missing = {}, []
    for cx in range(cx0 - reach, cx0 + reach + 1):
        for cz in range(cz0 - reach, cz0 + reach + 1):
            chunk = region_chunk(world, cx, cz, END)
            if not chunk or not str(chunk['Status']).endswith('full'):
                missing.append((cx, cz)); continue
            for section in chunk['sections']:
                table = section.get('block_states')
                if not table: continue
                palette = []
                for s in table['palette']:
                    if not isinstance(s, dict):
                        palette.append((str(s), DEFAULTS.get(str(s), ()))); continue
                    props = tuple(sorted((k, str(v)) for k, v in s.get('Properties', s.get('properties', {})).items()))
                    name = str(s.get('Name', s.get('id', s.get(''))))
                    palette.append((name, props or DEFAULTS.get(name, ())))
                if palette == [("minecraft:air", ())]: continue
                y0 = 16 * int(section['Y'])
                data = table.get('data')
                for i in range(4096):
                    b = at(palette, data, i, 4)
                    if b[0] != "minecraft:air":
                        out[(16 * cx + i % 16, y0 + i // 256, 16 * cz + i // 16 % 16)] = b
    return out, missing


if mode == "compare":
    assert _REPORT, "REPORT: vanilla blocks.json"
    expected = json.loads((root / "fabric" / "locate-cold.json").read_text())
    for phase in ("cold", "warm"):
        path = root / "pumpkin" / f"locate-{phase}.json"
        if path.exists():
            print(phase, "locate", "same" if json.loads(path.read_text()) == expected else
                  f"differs: {json.loads(path.read_text())} vs {expected}")
    for pos in json.loads((root / "fabric" / "city.json").read_text()):
      print(pos["locate"])
      # The outer ring's decoration depends on chunks never generated; it is checked only for
      # city blocks, so a city cut by the square shows up.
      f, fm = blocks(root / "fabric" / "world", pos["cx"], pos["cz"])
      edge = sum(b[0] in CITY and max(abs((k[0] >> 4) - pos["cx"]), abs((k[2] >> 4) - pos["cz"])) == RADIUS
                 for k, b in f.items())
      print("  fabric city blocks in the outer ring of chunks:", edge)
      f, fm = blocks(root / "fabric" / "world", pos["cx"], pos["cz"], RADIUS - 1)
      for phase in ("cold", "warm"):
        world = root / "pumpkin" / f"world-{phase}"
        if not world.exists(): continue
        p, pm = blocks(world, pos["cx"], pos["cz"], RADIUS - 1)
        keys = f.keys() | p.keys()
        diff = [k for k in keys if f.get(k) != p.get(k)]
        ordered = [k for k in diff if order_dependent(k, f.get(k) or p.get(k))]
        diff = [k for k in diff if k not in ordered]
        print(phase, f"wall blocks held across a chunk border, kept or dropped by decoration order: {len(ordered)}")
        in_city = [k for k in diff if f.get(k, ("",))[0] in CITY or p.get(k, ("",))[0] in CITY]
        print(phase, f"city differences {len(in_city)}; others by block",
              Counter(f.get(k, p.get(k))[0] for k in diff if k not in in_city).most_common(5))
        city = lambda d: sum(b[0] in CITY for b in d.values())
        print(phase, f"city blocks fabric {city(f)} pumpkin {city(p)}")
        print(phase, f"fabric {len(f)} blocks, pumpkin {len(p)}, different {len(diff)}, missing f={fm} p={pm}")
        print("  by fabric block", Counter(f.get(k, ("air",))[0] for k in diff).most_common(12))
        print("  by pumpkin block", Counter(p.get(k, ("air",))[0] for k in diff).most_common(12))
        for k in sorted(diff, key=lambda k: (k[1], k[0], k[2]))[:int(os.environ.get("SHOW", "15"))]:
            print("  ", k, f.get(k), p.get(k))
    sys.exit()

mods = sorted(Path(os.environ["MODS"]).glob("*.jar")) if os.environ.get("MODS") else []
folder = root / mode
port = free_port()
if mode == "fabric":
    instance(runtime / "filament-entity.8GniT5/fabric-1yy1pvzc/server", folder, mods)
    properties = folder / "server.properties"
    text = re.sub(r"(?m)^level-type=.*$", "level-type=minecraft\\:normal", properties.read_text())
    text = re.sub(r"(?m)^generate-structures=.*$", "generate-structures=true", text)
    text = re.sub(r"(?m)^max-tick-time=.*$", "max-tick-time=-1", text)  # the flush of ~500 chunks is one long tick
    properties.write_text(re.sub(r"(?m)^server-port=.*$", f"server-port={port}", text))
    command = fabric_command(runtime / "java25/bin/java")
else:
    (folder / "mods").mkdir(parents=True); (folder / "plugins").mkdir()
    for jar in mods: shutil.copy2(jar, folder / "mods")
    (folder / "pumpkin.toml").write_text('seed = "20261119"\n')
    if os.environ.get("COMPAT_BIN"):
        command = [os.environ["COMPAT_BIN"], "run-content-aot", folder, os.environ["HOST_BIN"], str(port)]
    else:
        command = [os.environ["HOST_BIN"], "--no-cooking-pot"]
        if os.environ.get("FABRIC_CODE"):
            command += ["--fabric-code", os.environ["FABRIC_CODE"]]
        command += ["--play", "--serve", str(port)]


def run(phase):
    log = folder / f"{phase}.log"
    # The warm start finds no compiler: the module comes from the profile's cache.
    argv = ["/usr/bin/env", "PATH=", *command] if phase == "warm" and os.environ.get("COMPAT_BIN") else command
    with launch(argv, folder, log) as server:
        if mode == "fabric":
            server_ready(server, log)
        else:
            wait_for(server, log, lambda r: "FABRIC_EXPERIMENT_READY" in r, 300)
        cmd = lambda line, pattern: ANSI.sub("", response(server, log, line, pattern, 300).group(0)).strip()
        cities = []
        for origin in os.environ.get("ORIGINS", "1500,1500").split(";"):
            ox, oz = origin.split(",")
            located = cmd(f"execute in {END} positioned {ox} 64 {oz} run locate structure minecraft:end_city",
                          r"(nearest|Could not)[^\r\n]*")
            print(phase, origin, located, flush=True)
            found = re.search(r"\[(-?\d+), ~, (-?\d+)\]", located)
            if found:
                x, z = map(int, found.groups())
                cities.append({"x": x, "z": z, "cx": x >> 4, "cz": z >> 4, "locate": located})
        (folder / f"locate-{phase}.json").write_text(json.dumps([c["locate"] for c in cities]))
        for area in filter(None, os.environ.get("AREAS", "").split(";")):
            x, z = map(int, area.split(","))
            cities.append({"x": x, "z": z, "cx": x >> 4, "cz": z >> 4, "locate": f"area {x}, {z}"})
        if mode == "fabric":
            (folder / "city.json").write_text(json.dumps(cities))
        corners = []
        for city in json.loads(((root / "fabric") / "city.json").read_text()):
            cx, cz = city["cx"], city["cz"]
            # Vanilla force-loads at most 256 chunks a command: strips of whole rows.
            width = 2 * RADIUS + 1
            for row in range(cx - RADIUS, cx + RADIUS + 1, 256 // width):
                last = min(row + 256 // width - 1, cx + RADIUS)
                cmd(f"execute in {END} run forceload add {row * 16} {(cz - RADIUS) * 16} "
                    f"{last * 16 + 15} {(cz + RADIUS) * 16 + 15}", r"[Mm]arked[^\r\n]*")
            corners += [(cx + a * RADIUS, cz + b * RADIUS) for a in (-1, 0, 1) for b in (-1, 0, 1)]
        deadline = time.monotonic() + 1500
        for qx, qz in corners:
            while time.monotonic() < deadline:
                if "passed" in cmd(f"execute in {END} if loaded {qx * 16} 63 {qz * 16}", r"Test (passed|failed)"):
                    break
                time.sleep(2)
        time.sleep(int(os.environ.get("SETTLE", "30")))
        cmd("save-all flush", r"Saved[^\r\n]*")
        try:
            response(server, log, "stop", r"Stopping|stopping", 60)
            server.wait(120)
        except Exception as e:
            print("ignored on stop:", e, flush=True)
    if mode == "pumpkin":
        shutil.copytree(folder / "world", folder / f"world-{phase}")


for phase in (["cold", "warm"] if mode == "pumpkin" else ["cold"]):
    try:
        run(phase)
    except RuntimeError as e:  # Fabric hangs on shutdown after the flushed save
        if mode != "fabric": raise
        print("ignored:", e, flush=True)
    if phase == "cold" and mode == "pumpkin":
        shutil.rmtree(folder / "world", ignore_errors=True)
        shutil.rmtree(folder / "config", ignore_errors=True)

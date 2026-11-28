"""The block states of a saved chunk, from its region file, as Fabric and Pumpkin write them."""
import gzip, io, struct, zlib
import nbtlib, lz4.block


def java_lz4(data):
    stream, out = io.BytesIO(data), bytearray()
    while stream.read(8):
        token, packed, raw, _ = struct.unpack("<BIII", stream.read(13))
        if not raw:
            break
        chunk = stream.read(packed)
        out.extend(chunk if token >> 4 == 1 else lz4.block.decompress(chunk, uncompressed_size=raw))
    return bytes(out)


def region_chunk(world, x, z, dimension="overworld"):
    name = f"r.{x // 32}.{z // 32}.mca"
    path = next((p for p in (world / f"dimensions/minecraft/{dimension}/region" / name, world / "region" / name) if p.is_file()), None)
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
    name = entry.get("Name", entry.get("id", entry.get("")))
    props = entry.get("Properties", entry.get("properties", {}))
    return str(name) + ("[" + ",".join(f"{k}={props[k]}" for k in sorted(props)) + "]" if props else "")


def chunk_states(world, cx, cz, dimension="overworld"):
    """`(x, y, z)` to the state of every block but air in the chunk."""
    chunk = region_chunk(world, cx, cz, dimension)
    found = {}
    if chunk is None:
        return found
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
            if name != "minecraft:air":
                found[(cx * 16 + index % 16, int(section["Y"]) * 16 + index // 256, cz * 16 + index // 16 % 16)] = name
    return found

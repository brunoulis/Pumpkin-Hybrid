"""Repurposed Structures stage 1: its two jigsaw structure types alone, Fabric 26.3 vs Pumpkin.

repurposed_structures.py strip <rs.jar> <fabric.jar> <pumpkin.jar> writes two copies of the mod
with only those structures, their sets and pools: processors become `minecraft:empty`, feature
elements empty elements, and its features, processors, loot, spawners, trades and advancements
are left out (with KEEP_PROCESSORS=1 the processors, block tags and spawners stay), as are the biome tags that add its dungeons and wells. The Fabric copy keeps the
code; the Pumpkin copy is data only. Blocks are then compared with formations.py.
"""
import json, os, re, sys, zipfile

JIGSAW = ("repurposed_structures:generic_jigsaw_structure", "repurposed_structures:generic_nether_jigsaw_structure")
# KEEP_PROCESSORS=1 keeps the processors, their block tags and the spawner lists (stage 2).
KEEP = os.environ.get("KEEP_PROCESSORS") == "1"
DROP = re.compile(r"^data/[^/]+/(advancement|loot_table|villager_trade|worldgen/(feature|placed_feature)|tags/(item|villager_trade))/" if KEEP else
                  r"^data/[^/]+/(advancement|loot_table|rs_spawners|villager_trade|worldgen/(feature|placed_feature|processor_list)|tags/(block|item|villager_trade))/")
rid = lambda s: s if ":" in s else "minecraft:" + s


def entries(jar, kind):
    found = {}
    for name in jar.namelist():
        if m := re.match(rf"data/([^/]+)/worldgen/{kind}/(.+)\.json$", name):
            found[f"{m[1]}:{m[2]}"] = (name, json.loads(jar.read(name)))
    return found


def element(e):
    if e["element_type"] == "minecraft:feature_pool_element":
        return {"element_type": "minecraft:empty_pool_element"}
    if "processors" in e and not KEEP:
        e["processors"] = "minecraft:empty"
    if "elements" in e:
        e["elements"] = [element(x) for x in e["elements"]]
    return e


def strip(source, fabric_out, pumpkin_out):
    with zipfile.ZipFile(source) as jar:
        structures = {k for k, (_, d) in entries(jar, "structure").items() if d["type"] in JIGSAW}
        kept = {k: n for k, (n, d) in entries(jar, "structure_set").items() if all(rid(s["structure"]) in structures for s in d["structures"])}
        sets, set_ids = set(kept.values()), set(kept)
        with zipfile.ZipFile(fabric_out, "w", zipfile.ZIP_DEFLATED) as fabric, zipfile.ZipFile(pumpkin_out, "w", zipfile.ZIP_DEFLATED) as pumpkin:
            for name in jar.namelist():
                if name.endswith("/"):
                    continue
                data, code = jar.read(name), not name.startswith("data/")
                if name.startswith("data/"):
                    if DROP.match(name) or "/tags/worldgen/biome/has_structure/dungeons/" in name or "/tags/worldgen/biome/has_structure/wells/" in name:
                        continue
                    if m := re.match(r"data/([^/]+)/worldgen/structure/(.+)\.json$", name):
                        if f"{m[1]}:{m[2]}" not in structures:
                            continue
                    elif re.match(r"data/[^/]+/worldgen/structure_set/", name) and name not in sets:
                        continue
                    elif "/worldgen/template_pool/" in name and name.endswith(".json"):
                        pool = json.loads(data)
                        for entry in pool["elements"]:
                            entry["element"] = element(entry["element"])
                        data = json.dumps(pool).encode()
                    elif "/tags/worldgen/structure_set/" in name:
                        tag = json.loads(data)
                        tag["values"] = [v for v in tag["values"] if (v if isinstance(v, str) else v["id"]).startswith("#") or rid(v if isinstance(v, str) else v["id"]) in set_ids]
                        data = json.dumps(tag).encode()
                    elif "/tags/worldgen/structure/" in name:
                        tag = json.loads(data)
                        tag["values"] = [v for v in tag["values"] if (v if isinstance(v, str) else v["id"]).startswith("#") or rid(v if isinstance(v, str) else v["id"]) in structures]
                        data = json.dumps(tag).encode()
                fabric.writestr(name, data)
                if not code:
                    pumpkin.writestr(name, data)
                elif name == "fabric.mod.json":
                    meta = json.loads(data)
                    for key in ("entrypoints", "mixins", "accessWidener", "depends"):
                        meta.pop(key, None)
                    pumpkin.writestr(name, json.dumps(meta))
    print(len(structures), "structures,", len(sets), "sets")


if __name__ == "__main__" and sys.argv[1] == "strip":
    strip(*sys.argv[2:5])

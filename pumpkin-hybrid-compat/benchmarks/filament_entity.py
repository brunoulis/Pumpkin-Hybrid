"""Compare native Filament entity persistence and generated resource-pack assets."""

import argparse
import json
from pathlib import Path
import shutil
import struct
import time
from zipfile import ZIP_DEFLATED, ZipFile

from dimension_mods import WORKSPACE, checksum
from join_play_time import download_artifact
from tin_networks import free_port, launch, response, wait_for


ENTITIES = {
    "basic_dunk": (8, {"max_health": 10.0, "follow_range": 25.0, "movement_speed": 0.2, "attack_damage": 5.0}),
    "deathrat": (10, {"max_health": 25.0, "follow_range": 25.0, "movement_speed": 0.4, "attack_damage": 5.0}),
}


def artifact(lock, role, supplied, work):
    if supplied is None:
        return download_artifact(lock, role, work)
    _, _, digest, _ = next(
        line.split() for line in (WORKSPACE / lock).read_text().splitlines()
        if line.startswith(f"{role} ")
    )
    checksum(supplied, digest)
    return supplied


def render_values(value):
    # Minecraft decodes model geometry as floats. Gson and Rust spell them differently.
    if isinstance(value, float):
        return struct.unpack("!f", struct.pack("!f", value))[0]
    if isinstance(value, dict):
        return {key: render_values(child) for key, child in value.items()}
    if isinstance(value, list):
        return [render_values(child) for child in value]
    return value


def compare_pack(actual, reference):
    roots = tuple(root for name in ENTITIES for root in (
        f"assets/bil/items/{name}_{name}_",
        f"assets/bil/models/item/{name}/",
        f"assets/bil/textures/item/{name}/",
    ))
    with ZipFile(actual) as native, ZipFile(reference) as fabric:
        names = {entry.filename for entry in fabric.infolist()
                 if entry.filename.startswith(roots) and not entry.is_dir()}
        assert len(names) == 44
        assert names == set(native.namelist()) - {"pack.mcmeta"}
        for name in sorted(names):
            if name.endswith((".json", ".mcmeta")):
                actual_json = render_values(json.loads(native.read(name)))
                expected_json = render_values(json.loads(fabric.read(name)))
                assert actual_json == expected_json, name
            else:
                assert native.read(name) == fabric.read(name), name
    return len(names)


def exercise(launcher, host, folder, reference_pack):
    command = [launcher, "run-content-aot", folder, host, str(free_port())]
    saved_uuids = {}
    for phase in ("cold", "warm"):
        log = folder / f"{phase}.log"
        if phase == "warm":
            command = ["/usr/bin/env", "PATH=", *command]
        with launch(command, folder, log) as server:
            wait_for(server, log, lambda text: "FABRIC_EXPERIMENT_READY" in text, 90)
            if reference_pack is not None:
                count = compare_pack(folder / "filament-resource-pack.zip", reference_pack)
                print(phase, count, "assets match Polymer", flush=True)
            maps = Path(f"/proc/{server.pid}/maps").read_text()
            cache = "compilado" if phase == "cold" else "reutilizado"
            if ("libjvm" in maps or "libjli" in maps or "/module.so" not in maps
                    or not any(f"Módulo AOT {cache}" in line and "(SimpleJoinMessages)" in line
                               for line in log.read_text().splitlines())):
                raise RuntimeError(f"Expected a native Bukkit module without Java. Log: {log}")

            def cmd(line, pattern):
                return response(server, log, line, pattern)

            cmd("forceload add 8 8", r"Marked|already marked|No chunks")
            until = time.monotonic() + 25
            while cmd("execute if loaded 8 201 8", r"Test (passed|failed)")[1] != "passed":
                if time.monotonic() >= until:
                    raise RuntimeError(f"Chunk never became active. Log: {log}")
                time.sleep(.25)
            for name, (x, attributes) in ENTITIES.items():
                entity = f"backrooms:{name}"
                tag = f"filament_probe_{name}"
                selector = f"@e[type={entity},tag={tag},limit=1]"
                if phase == "cold":
                    cmd(f"setblock {x} 200 8 minecraft:stone", r"Changed|already")
                    cmd(
                        f'summon {entity} {x}.5 201 8.5 '
                        f'{{NoAI:1b,PersistenceRequired:1b,Tags:["{tag}"]}}',
                        r"Summoned",
                    )
                cmd("execute if entity " + selector, r"Test passed\. Count: 1")
                cmd(f"execute unless entity @e[type=minecraft:block_display,tag={tag}]", r"Test passed")
                for attribute, expected in attributes.items():
                    actual = float(cmd(f"attribute {selector} minecraft:{attribute} base get",
                                       r"(?i)base value[^\r\n]* is ([\d.]+)")[1])
                    if abs(actual - expected) > 1e-6:
                        raise RuntimeError(f"{attribute}: expected {expected}, got {actual}. Log: {log}")
                health = float(cmd(f"data get entity {selector} Health", r"entity data: ([\d.]+)f")[1])
                assert health == attributes["max_health"]
                cmd(f"data get entity {selector} NoAI", r"entity data: 1b")
                uuid = cmd(f"data get entity {selector} UUID", r"(\[I;[^\]]+\])")[1]
                if phase == "warm" and uuid != saved_uuids[name]:
                    raise RuntimeError(f"Expected the same UUID for {name} after restarting. Log: {log}")
                saved_uuids[name] = uuid
                print(phase, name, uuid, attributes, flush=True)
            cmd("save-all flush", r"Saved")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("launcher", "host", "work"):
        parser.add_argument(f"--{option}", type=lambda path: Path(path).resolve(), required=True)
    for option in ("aria-jar", "plugin-jar", "reference-pack"):
        parser.add_argument(f"--{option}", type=lambda path: Path(path).resolve())
    args = parser.parse_args()
    args.work.mkdir()
    source = artifact("worldgen-artifacts.lock", "aria-backrooms", args.aria_jar, args.work)
    plugin = artifact("content-artifacts.lock", "simple-join-messages", args.plugin_jar, args.work)

    native = args.work / "pumpkin"
    (native / "mods").mkdir(parents=True)
    (native / "plugins").mkdir()
    with ZipFile(source) as original, ZipFile(native / "mods" / "renamed.jar", "x", ZIP_DEFLATED) as probe:
        for name in ENTITIES:
            for path in (
                f"data/backrooms/filament/entity/{name}.json",
                f"data/backrooms/filament/model/{name}.ajblueprint",
                f"assets/backrooms/textures/item/entity/{name}.png",
            ):
                probe.writestr(path, original.read(path))
        probe.writestr("fabric.mod.json", '{"schemaVersion":1,"id":"entity_probe","version":"1.0"}')
    shutil.copy2(plugin, native / "plugins")
    exercise(args.launcher, args.host, native, args.reference_pack)


if __name__ == "__main__":
    main()

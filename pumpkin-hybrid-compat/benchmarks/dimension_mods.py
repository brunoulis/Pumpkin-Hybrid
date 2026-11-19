"""Exercise new dimensions and End terrain in the original Fabric 26.3 JARs."""

import argparse
import hashlib
from pathlib import Path
import re
import shutil
import time
from urllib.request import Request, urlopen

from tin_networks import (
    FABRIC_READY, copy_entries, fabric_command, fabric_properties, free_port, launch, response, wait_for,
)

WORKSPACE = Path(__file__).resolve().parents[1]
SEED = 20261119
FABRIC_LAUNCHER_SHA256 = "70446947655b4f8f286aba896aa4c19a255e8ca8a730636ef2a6017ae4415d95"
LAYERS = {
    "overworld": ((-64, "bedrock"), (-63, "deepslate"), (-2, "stone"), (63, "grass_block")),
    "nether": ((0, "bedrock"), (63, "netherrack")),
    "end": ((0, "bedrock"), (63, "end_stone")),
}
SURFACES = {
    "modded": [(0, 0, 51), (1280, 0, 172), (1792, 256, 0), (2048, 1536, 101)],
    "control": [(0, 0, 68), (1280, 0, 0), (1792, 256, 0), (2048, 1536, 59)],
}


def checksum(path, expected):
    with path.open("rb") as source:
        actual = hashlib.file_digest(source, "sha256").hexdigest()
    if actual != expected:
        raise RuntimeError(f"SHA-256 incorrecto para {path}: {actual}")


def original_jars(template, work):
    api = next(
        line.split()
        for line in (WORKSPACE / "content-artifacts.lock").read_text().splitlines()
        if line.startswith("fabric-api ")
    )
    api_jar = template / api[1]
    checksum(api_jar, api[2])
    mods = []
    for line in (WORKSPACE / "worldgen-artifacts.lock").read_text().splitlines():
        role, filename, digest, url = line.split()
        if role not in {"mining", "nullscape"}:
            continue
        jar = work / Path(filename).name
        request = Request(url, headers={"User-Agent": "Pumpkin-Hybrid/worldgen-reference"})
        with urlopen(request, timeout=60) as source, jar.open("xb") as target:
            shutil.copyfileobj(source, target)
        checksum(jar, digest)
        mods.append(jar)
    return api_jar, mods


def instance(template, directory, jars):
    copy_entries(template, directory, ("eula.txt", "fabric-server.jar", "libraries",
                                       "server.properties", "versions"))
    (directory / "mods").mkdir()
    for jar in jars:
        shutil.copy2(jar, directory / "mods")
    properties = directory / "server.properties"
    fabric_properties(properties, free_port(), False)
    text = re.sub(r"(?m)^level-seed=.*$", f"level-seed={SEED}", properties.read_text())
    properties.write_text(text)


def server_ready(engine, log):
    wait_for(engine, log, lambda report: FABRIC_READY in report and "For help, type" in report, 135)


def load_chunk(engine, log, dimension, x, z):
    response(engine, log, f"execute in {dimension} run forceload add {x} {z}", r"Marked chunk")
    deadline = time.monotonic() + 60
    while time.monotonic() < deadline:
        result = response(
            engine, log, f"execute in {dimension} if loaded {x} 63 {z}", r"Test (passed|failed)",
        )
        if result[1] == "passed":
            return
        time.sleep(.2)
    raise RuntimeError(f"No se cargó el chunk de {dimension} en {x}, {z}. {log}")


def expect_block(engine, log, dimension, x, y, z, block):
    response(
        engine, log, f"execute in {dimension} if block {x} {y} {z} minecraft:{block}",
        r"Test passed",
    )


def end_surfaces(engine, log, label):
    results = []
    dimension = "minecraft:the_end"
    marker = '@e[type=minecraft:marker,tag=hybrid_surface,limit=1]'
    for x, z, _ in SURFACES[label]:
        load_chunk(engine, log, dimension, x, z)
        response(
            engine, log,
            f'execute in {dimension} positioned {x} 0 {z} positioned over world_surface '
            'run summon minecraft:marker ~ ~ ~ {Tags:["hybrid_surface"]}',
            r"Summoned new Marker",
        )
        coords = response(
            engine, log, f"execute in {dimension} run data get entity {marker} Pos",
            r"entity data: \[(-?\d+(?:\.\d+)?)d, (-?\d+(?:\.\d+)?)d, (-?\d+(?:\.\d+)?)d\]",
        )
        results.append((x, z, int(float(coords[2]))))
        response(engine, log, f"execute in {dimension} run kill {marker}", r"Killed")
    if results != SURFACES[label]:
        raise RuntimeError(f"Alturas inesperadas para {label}: {results}. {log}")
    condition = "unless" if label == "modded" else "if"
    response(
        engine, log,
        f"execute in {dimension} {condition} block 1280 171 0 minecraft:air",
        r"Test passed",
    )
    print(label, "End (x, z, altura)", results, flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("java", "fabric-template", "work"):
        parser.add_argument(f"--{option}", required=True, type=lambda p: Path(p).resolve())
    args = parser.parse_args()
    args.work.mkdir()
    checksum(args.fabric_template / "fabric-server.jar", FABRIC_LAUNCHER_SHA256)
    api, mods = original_jars(args.fabric_template, args.work)
    command = fabric_command(args.java)
    modded = args.work / "fabric-modded"
    instance(args.fabric_template, modded, [api, *mods])
    log = modded / "reference.log"
    with launch(command, modded, log) as engine:
        server_ready(engine, log)
        for name, layers in LAYERS.items():
            dimension = f"everyminingdimension:{name}_mining_dimension"
            load_chunk(engine, log, dimension, 8, 8)
            for y, block in layers:
                expect_block(engine, log, dimension, 8, y, 8, block)
            response(
                engine, log, f"execute in {dimension} run setblock 8 70 8 minecraft:gold_block",
                r"Changed the block",
            )
            print(dimension, "capas", layers, flush=True)
        end_surfaces(engine, log, "modded")

    log = modded / "reload.log"
    with launch(command, modded, log) as engine:
        server_ready(engine, log)
        for name in LAYERS:
            dimension = f"everyminingdimension:{name}_mining_dimension"
            expect_block(engine, log, dimension, 8, 70, 8, "gold_block")
        print("Recuperados los bloques guardados en las tres dimensiones nuevas", flush=True)

    control = args.work / "fabric-control"
    instance(args.fabric_template, control, [api])
    log = control / "reference.log"
    with launch(command, control, log) as engine:
        server_ready(engine, log)
        end_surfaces(engine, log, "control")


if __name__ == "__main__":
    main()

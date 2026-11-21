"""Compare native Filament entity persistence and generated resource-pack assets."""

import argparse
from itertools import groupby
from hashlib import sha1
from http.client import HTTPConnection
import json
from pathlib import Path
import re
import shutil
from socket import create_connection
from urllib.parse import urlsplit
import struct
import time
from zipfile import ZIP_DEFLATED, ZipFile

from dimension_mods import WORKSPACE, checksum
from join_play_time import download_artifact
from tin_networks import free_port, launch, launch_client, response, wait_for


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


def verify_delivery(folder, port):
    expected = (folder / "filament-resource-pack.zip").read_bytes()
    digest = sha1(expected).hexdigest()
    uri = f"/pumpkin-hybrid/filament/{digest}.zip"
    for method, path, status in (("HEAD", uri, 200), ("GET", uri, 200),
                                 ("GET", "/pumpkin-hybrid/filament/missing.zip", 404)):
        connection = HTTPConnection("127.0.0.1", port, timeout=5)
        try:
            connection.request(method, path)
            response = connection.getresponse()
            body = response.read()
            assert response.status == status, (method, path, response.status)
            if status == 200:
                assert int(response.getheader("Content-Length")) == len(expected)
                assert body == (expected if method == "GET" else b"")
        finally:
            connection.close()
    return digest


def verify_game_status(port):
    def varint(stream):
        value = 0
        for shift in range(0, 35, 7):
            part = stream.read(1)
            if not part:
                raise RuntimeError("Incomplete Minecraft status response")
            value |= (part[0] & 127) << shift
            if part[0] < 128:
                return value
        raise RuntimeError("Invalid Minecraft status response length")

    host = b"a" * 63 + b"."
    java_26_3_protocol = b"\x89\x06"  # VarInt 777.
    handshake = b"\x00" + java_26_3_protocol + bytes([len(host)]) + host + struct.pack(">HB", port, 1)
    assert len(handshake) == ord("G")
    with create_connection(("127.0.0.1", port), timeout=5) as connection:
        # An ordinary game frame can begin with the same byte as HTTP GET.
        connection.sendall(b"G")
        time.sleep(.02)
        connection.sendall(handshake + b"\x01\x00")
        with connection.makefile("rb") as stream:
            assert 0 < varint(stream) < 32768
            assert varint(stream) == 0
            size = varint(stream)
            assert 0 < size < 32768
            assert "players" in json.loads(stream.read(size))


def sample_animation(client, output, client_dir):
    offset = output.stat().st_size
    (client_dir / "game/flight.action").write_text("animation")
    wait_for(client, output, lambda text: "FILAMENT_ANIMATION_END" in text, 20, offset)
    text = output.read_bytes()[offset:].decode(errors="replace")
    poses = {}
    for name, x, z, y, rotation in re.findall(
        r"FILAMENT_POSE bil:basic_dunk_basic_dunk_(\S+) (\S+) (\S+) (\S+) (\S+)", text
    ):
        poses.setdefault(name, []).append(tuple(map(float, (x, z, y, rotation))))
    return poses


def inspect_animation(server, log, client, output, client_dir):
    def cmd(line, pattern):
        return response(server, log, line, pattern)

    body = "ceb4b461-a636-8d6b-ad1d-5ce7f8741b2b"
    front_leg = "9fe3a13c-8be4-f7ff-b969-9edf2979ea37"
    poses = sample_animation(client, output, client_dir)
    idle = [row[2] for row in poses.get(body, [])]
    if not any(abs(value + 0.615) < 0.012 for value in idle):
        raise RuntimeError(f"Missing the idle body pose. Log: {output}")

    cmd("forceload add -8 -8 24 24", r"Marked")
    cmd("fill -8 200 -8 24 200 24 minecraft:stone", r"Filled|blocks filled|Successfully filled")
    cmd('data merge entity @e[type=backrooms:basic_dunk,tag=filament_probe_basic_dunk,limit=1] {NoAI:0b}',
        r"Modified entity data")
    deadline = time.monotonic() + 66
    positions = []
    leg = []
    while time.monotonic() < deadline:
        poses = sample_animation(client, output, client_dir)
        rows = poses.get(front_leg, [])
        positions.extend((row[0], row[1]) for row in rows)
        leg.extend(row[3] for row in rows)
        if positions and leg and max(leg) > 0.35 and min(leg) < -0.35:
            x, z = positions[0]
            if any((px - x) ** 2 + (pz - z) ** 2 > 0.25 for px, pz in positions):
                print(f"idle body {min(idle):.5f}; AI walking leg {min(leg):.5f} to {max(leg):.5f}", flush=True)
                return
    raise RuntimeError(f"Missing AI-driven walk cycle. Log: {output}")


def inspect_interaction(server, log, client, output, client_dir):
    selector = "@e[type=backrooms:basic_dunk,tag=filament_probe_basic_dunk,limit=1]"
    response(server, log, "setblock 9 200 11 minecraft:smooth_stone", r"Changed|already")
    response(server, log, "tp PumpkinBench 9.5 201 11.5 180 0", r"Teleported")

    def hitbox(action, size):
        deadline = time.monotonic() + 5
        while True:
            offset = output.stat().st_size
            (client_dir / "game/flight.action").write_text(action)
            wait_for(client, output, lambda text: "FILAMENT_HITBOX_END" in text, 10, offset)
            text = output.read_bytes()[offset:].decode(errors="replace")
            if f"FILAMENT_HITBOX {size}" in text:
                return
            if action == "attack" or time.monotonic() >= deadline:
                raise RuntimeError(f"Expected hitbox {size}; client reported {text.strip()}. Log: {output}")

    response(server, log, f"attribute {selector} minecraft:scale base set 1.5", r"(?i)set.*base value|base value.*set")
    hitbox("hitbox", "1.500 0.750")
    response(server, log, f"attribute {selector} minecraft:scale base set 1", r"(?i)set.*base value|base value.*set")
    hitbox("hitbox", "1.000 0.500")
    hitbox("attack", "1.000 0.500")
    until = time.monotonic() + 5
    while True:
        health = response(server, log, f"data get entity {selector} Health", r"entity data: ([\d.]+)f")[1]
        if float(health) == 9.0:
            print("hitbox 1.500 x 0.750 after scaling, 1.000 x 0.500 after restoring; owner health",
                  health, flush=True)
            return
        if time.monotonic() >= until:
            raise RuntimeError(f"Expected 9 health on the owning mob, got {health}. Log: {log}")
        time.sleep(.1)


def inspect_collision(server, log, client, output, client_dir):
    # Leaving spectator for creative can retain flight, which changes ground friction.
    response(server, log, "gamemode survival PumpkinBench", r"Survival")
    response(server, log, "fill 3 200 3 13 200 13 minecraft:stone", r"Filled|filled")
    selector = "@e[type=backrooms:basic_dunk,tag=filament_probe_basic_dunk,limit=1]"

    def sample(scale, width, expected_z):
        response(server, log, "tp PumpkinBench 9.5 201 8.8 180 0", r"Teleported")
        offset = output.stat().st_size
        (client_dir / "game/flight.action").write_text("collision")
        wait_for(client, output, lambda text: "FILAMENT_COLLISION_END" in text, 15, offset)
        text = output.read_bytes()[offset:].decode(errors="replace")
        entries = re.findall(r"FILAMENT_COLLIDER ([^\r\n]+)", text)
        expected = (f"1 {scale:.5f} {width:.5f} {width:.5f} 9.50000 201.00000 "
                    "true true true true entity.minecraft.block_display")
        if entries != [expected]:
            raise RuntimeError(f"Unexpected Dunk collider {entries}. Log: {output}")
        positions = [tuple(map(float, row)) for row in re.findall(
            r"FILAMENT_COLLISION_PLAYER (\S+) (\S+) (\S+)", text
        )]
        x, y, z = positions[-1]
        if max(abs(x - 9.5), abs(y - 201), abs(z - expected_z)) > .06:
            raise RuntimeError(f"Unexpected displacement from the Dunk: {positions}. Log: {output}")
        print(f"mounted collider {width:.5f} blocks wide; player moved from z=8.8 to {z:.5f}", flush=True)

    sample(1.0, .52, 9.16)
    response(server, log, f"attribute {selector} minecraft:scale base set 0.25", r"(?i)set.*base value|base value.*set")
    time.sleep(.25)
    sample(.0625, .0325, 8.88)
    response(server, log, f"attribute {selector} minecraft:scale base set 1", r"(?i)set.*base value|base value.*set")
    response(server, log, "gamemode creative PumpkinBench", r"Creative")


def inspect_hurt_tint(server, log, client, output, client_dir, dunk_models):
    selector = "@e[type=backrooms:basic_dunk,tag=filament_probe_basic_dunk,limit=1]"
    offset = output.stat().st_size
    (client_dir / "game/flight.action").write_text("dye")
    wait_for(client, output, lambda text: re.search(r"FILAMENT_DYE \d+ bil:basic_dunk_", text), 15, offset)
    response(server, log, f"damage {selector} 1 minecraft:generic", r"(?i)applied.*damage|damaged")
    wait_for(client, output, lambda text: "FILAMENT_DYE_END" in text, 20, offset)
    text = output.read_bytes()[offset:].decode(errors="replace")
    colors = {}
    for tick, model, color in re.findall(r"FILAMENT_DYE (\d+) (bil:basic_dunk_basic_dunk_\S+) (\S+)", text):
        colors.setdefault(model, []).append((int(tick), color))
    if colors.keys() != dunk_models:
        raise RuntimeError(f"Expected {dunk_models}, got {colors.keys()}. Log: {output}")
    durations = []
    for model, samples in colors.items():
        if [tick for tick, _ in samples] != list(range(60, 0, -1)):
            raise RuntimeError(f"Expected one sample per tick for {model}. Log: {output}")
        stages = [(value, len(list(rows))) for value, rows in groupby(color for _, color in samples)]
        if [value for value, _ in stages] != ["ffffffff", "ff7e7e", "ffffffff"]:
            raise RuntimeError(f"Unexpected tint transitions for {model}: {stages}. Log: {output}")
        durations.append(stages[1][1])
    if min(durations) < 6 or max(durations) > 14:
        raise RuntimeError(f"Unexpected tint duration in client ticks: {durations}. Log: {output}")
    print(f"seven unchanged models tinted ff7e7e for {min(durations)}–{max(durations)} client ticks", flush=True)
    response(server, log, f"data merge entity {selector} {{Health:10f}}", r"Modified entity data")


def inspect_projection(client_command, port, folder, phase, server, log, digest, args):
    client_dir = folder / f"client-{phase}"
    player = "PumpkinBench"
    def cmd(line, pattern):
        return response(server, log, line, pattern)

    with ZipFile(folder / "filament-resource-pack.zip") as pack:
        eligible = re.compile(r"assets/bil/items/([^/]+_[0-9a-f-]{36})\.json")
        ids = {f"bil:{match[1]}" for path in pack.namelist() if (match := eligible.fullmatch(path))}
    dunk = {key for key in ids if key.startswith("bil:basic_dunk_basic_dunk_")}
    deathrat = ids - dunk
    assert len(dunk) == 7 and len(deathrat) == 6

    with launch_client(client_command, port, player, client_dir, False) as (client, output):
        wait_for(client, output, lambda text: "FILAMENT_CLIENT_READY" in text, 180)
        downloads = client_dir / "game/downloads"
        pack_size = (folder / "filament-resource-pack.zip").stat().st_size
        received = [path for path in downloads.rglob("*")
                    if path.is_file() and path.stat().st_size == pack_size
                    and sha1(path.read_bytes()).hexdigest() == digest]
        transfers = [json.loads(line) for line in (downloads / "log.json").read_text().splitlines()]
        matching = any(
            entry.get("hash") == digest and urlsplit(entry["url"]).port == port
            and urlsplit(entry["url"]).path == f"/pumpkin-hybrid/filament/{digest}.zip"
            for entry in transfers
        )
        local_packs = client_dir / "game/resourcepacks"
        if not received or not matching or any(path.is_file() for path in local_packs.rglob("*")):
            raise RuntimeError(f"Expected native HTTP download. Log: {output}")
        print(phase, "fresh client downloaded the SHA-1 verified pack", flush=True)
        if phase == "cold":
            cmd(f"gamemode spectator {player}", r"Spectator")
        cmd(f"tp {player} 8.5 202 12.5 180 0", r"Teleported")

        def sample():
            offset = output.stat().st_size
            (client_dir / "game/flight.action").touch()
            wait_for(client, output, lambda text: "FILAMENT_END" in text, 10, offset)
            text = output.read_bytes()[offset:].decode(errors="replace")
            entries = re.findall(r"FILAMENT_PART (\S+) (\S+) (\S+) (\S+) (true|false)", text)
            parts = {name: tuple(map(float, (x, y, z))) for name, x, y, z, baked in entries}
            if len(parts) != len(entries) or any(baked != "true" for *_, baked in entries):
                raise RuntimeError(f"Duplicate or unbaked projection. Log: {output}")
            return parts, "FILAMENT_AUXILIARY_PRESENT" in text

        def expect(groups, removed_auxiliaries=False):
            deadline = time.monotonic() + 15
            while True:
                parts, auxiliary_present = sample()
                expected = {key: pos for keys, pos in groups for key in keys}
                if (not removed_auxiliaries or not auxiliary_present) and parts.keys() == expected.keys() and all(
                    max(abs(axis - target) for axis, target in zip(parts[key], pos, strict=True)) < 0.02
                    for key, pos in expected.items()
                ):
                    return
                if time.monotonic() >= deadline:
                    raise RuntimeError(f"Unexpected projection {parts}, observed auxiliary present: "
                                       f"{auxiliary_present}. Log: {output}")
                time.sleep(.1)

        rat_at = (deathrat, (10.5, 201.375, 8.5))
        expect(((dunk, (8.5, 201.5, 8.5)), rat_at))
        print(phase, "13 model parts baked and paired", flush=True)
        if phase == "warm":
            dunk_selector = "@e[type=backrooms:basic_dunk,tag=filament_probe_basic_dunk]"
            cmd("setblock 9 200 8 minecraft:stone", r"Changed|already")
            cmd(f"tp {dunk_selector} 9.5 201 8.5", r"Teleported")
            expect(((dunk, (9.5, 201.5, 8.5)), rat_at))
            if args.interaction or args.animation or args.collision:
                # Spectators cannot attack and do not keep the stroll goal active.
                cmd(f"gamemode creative {player}", r"Creative")
            if args.collision:
                inspect_collision(server, log, client, output, client_dir)
            if args.hurt_tint:
                inspect_hurt_tint(server, log, client, output, client_dir, dunk)
            if args.interaction:
                inspect_interaction(server, log, client, output, client_dir)
            if args.animation:
                inspect_animation(server, log, client, output, client_dir)
            cmd(f"kill {dunk_selector}", r"Killed")
            expect((rat_at,), removed_auxiliaries=args.interaction or args.collision)
            if args.interaction:
                offset = output.stat().st_size
                (client_dir / "game/flight.action").write_text("late-attack")
                wait_for(client, output, lambda text: "FILAMENT_LATE_ATTACK_CONNECTED" in text, 10, offset)
                cmd("list", r"PumpkinBench")
                print(phase, "late attack after hitbox removal left the client connected", flush=True)
            print(phase, "Dunk parts follow movement and removal", flush=True)


def exercise(args, folder):
    port = free_port()
    command = [args.launcher, "run-content-aot", folder, args.host, str(port)]
    saved_uuids = {}
    for phase in ("cold", "warm"):
        log = folder / f"{phase}.log"
        if phase == "warm":
            command = ["/usr/bin/env", "PATH=", *command]
        with launch(command, folder, log) as server:
            wait_for(server, log, lambda text: "FABRIC_EXPERIMENT_READY" in text, 90)
            digest = verify_delivery(folder, port)
            verify_game_status(port)
            print(phase, "pack served on the game port", digest, flush=True)
            if args.reference_pack is not None:
                count = compare_pack(folder / "filament-resource-pack.zip", args.reference_pack)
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
            if args.client_command is not None:
                if phase == "cold":
                    cmd("setblock 8 201 12 minecraft:stone", r"Changed|already")
                    cmd("setworldspawn 8 202 12", r"Set .*spawn")
                inspect_projection(args.client_command, port, folder, phase, server, log, digest, args)
            cmd("save-all flush", r"Saved")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("launcher", "host", "work"):
        parser.add_argument(f"--{option}", type=lambda path: Path(path).resolve(), required=True)
    for option in ("aria-jar", "plugin-jar", "reference-pack", "client-command"):
        parser.add_argument(f"--{option}", type=lambda path: Path(path).resolve())
    parser.add_argument("--animation", action="store_true", help="sample idle and AI-driven walk in the client")
    parser.add_argument("--interaction", action="store_true", help="attack the projected interaction in the client")
    parser.add_argument("--collision", action="store_true", help="measure the mounted collider and player movement")
    parser.add_argument("--hurt-tint", action="store_true", help="record item display colors before and after damage")
    args = parser.parse_args()
    if (args.animation or args.interaction or args.collision or args.hurt_tint) and args.client_command is None:
        parser.error("client checks require --client-command")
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
    exercise(args, native)


if __name__ == "__main__":
    main()

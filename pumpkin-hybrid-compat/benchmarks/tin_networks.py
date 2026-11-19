"""Compare Tech Reborn tin networks in Fabric and the Pumpkin AOT content host."""

import argparse
from contextlib import ExitStack, contextmanager
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import signal
import socket
import statistics
import subprocess
import time
import tomllib

from idle import ANSI, PERCENTILES, cpu_ticks, memory_kib, send, stop, wait_for

PLAYERS = ("PumpkinBench", "PumpkinBench2")
PLAYER_DISTANCE = 5
STAGING_Z = 8.5
WALK_START_Z = 10.5
FABRIC_READY = "Loading Minecraft 26.3 with Fabric Loader 0.20.1"
FABRIC_FILES = (
    ".fabric", "eula.txt", "config", "fabric-server.jar", "libraries", "mods",
    "server.properties", "versions",
)


def locations(lines):
    return [(180 + 2 * (index // 8), 1 + 2 * (index % 8)) for index in range(lines)]


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


@contextmanager
def launch(command, directory, log):
    env = {**os.environ, "RAYON_NUM_THREADS": "4", "RUST_LOG": "info", "NO_COLOR": "1"}
    with log.open("x") as out, subprocess.Popen(
        command, cwd=directory, stdin=subprocess.PIPE, stdout=out,
        stderr=subprocess.STDOUT, text=True, env=env,
    ) as process:
        try:
            yield process
        finally:
            stop(process)
        if process.returncode != 0:
            raise RuntimeError(f"Server stopped with {process.returncode}. Log: {log}")


@contextmanager
def launch_client(command, port, name, directory, moving, peer=""):
    directory.mkdir()
    log = directory / "client.log"
    with log.open("x") as out, subprocess.Popen(
        [command, str(port), name], cwd=directory, stdin=subprocess.DEVNULL,
        stdout=out, stderr=subprocess.STDOUT, start_new_session=True,
        env={**os.environ, "PUMPKIN_BENCHMARK_MOVING": str(int(moving)),
             "PUMPKIN_BENCHMARK_PEER": peer},
    ) as process:
        try:
            yield process, log
        finally:
            try:
                os.killpg(process.pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
            try:
                process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                try:
                    os.killpg(process.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                process.wait()


def check_players(server, server_log, connected):
    for client, client_log in connected.values():
        if client.poll() is not None:
            raise RuntimeError(f"Client exited with {client.returncode}. Log: {client_log}")
    roster = response(server, server_log, "list",
                      r"There are (\d+) of a max of \d+ players online: *([^\r\n]*)")
    online = {name.strip() for name in roster[2].split(",") if name.strip()}
    if int(roster[1]) != len(connected) or online != set(connected):
        raise RuntimeError(f"Expected {', '.join(connected)}. Received: {roster[0]}")


def check_peer_reports(connected, event):
    for name, peer in (PLAYERS, PLAYERS[::-1]):
        client, client_log = connected[name]
        marker = f"PUMPKIN_BENCHMARK_PEER_{event} {peer}"
        def observed(text):
            if "prior to sending player info" in text:
                raise RuntimeError(f"A player spawn arrived before its profile. Log: {client_log}")
            return any(line.endswith(marker) for line in text.splitlines())
        wait_for(client, client_log, observed, 15)


def player_position(server, log, name):
    match = response(server, log, f"data get entity {name} Pos",
                     r"entity data: \[([^\]\r\n]+)\]")
    x, y, z = (float(axis.strip().rstrip("dD")) for axis in match[1].split(","))
    return x, y, z


def walked_distance(staging, end):
    x, y, z = end
    distance = z - WALK_START_Z
    if abs(x - staging[0]) > 0.5 or abs(y - staging[1]) > 0.01 or not 16 <= distance <= 70:
        raise ValueError(f"Invalid player walk from {staging} to {end}")
    return distance


def response(process, log, command, pattern, timeout=20):
    offset = log.stat().st_size
    send(process, command)
    return wait_for(
        process, log, lambda report: re.search(pattern, ANSI.sub("", report), re.M),
        timeout, offset,
    )


def copy_entries(source, destination, entries):
    destination.mkdir()
    for entry in entries:
        path = source / entry
        if path.is_dir():
            shutil.copytree(path, destination / entry)
        else:
            shutil.copy2(path, destination / entry)


def fabric_properties(path, port, with_player):
    overrides = {
        "server-ip": "127.0.0.1",
        "server-port": str(port),
        "level-name": "world",
        "level-seed": "1",
        "level-type": "minecraft:flat",
        "generate-structures": "false",
        "pause-when-empty-seconds": "-1",
    }
    if with_player:
        overrides.update({
            "online-mode": "false",
            "view-distance": str(PLAYER_DISTANCE),
            "simulation-distance": str(PLAYER_DISTANCE),
        })
    lines = path.read_text().splitlines()
    retained = [line for line in lines if line.partition("=")[0] not in overrides]
    path.write_text("\n".join(retained + [f"{key}={value}" for key, value in overrides.items()]) + "\n")


def configure_pumpkin_player(path):
    text = path.read_text()
    section = re.search(r"(?ms)^\[networking\.java\][ \t]*\n(.*?)(?=^\[|\Z)", text)
    if not section:
        raise RuntimeError(f"Missing [networking.java] in {path}")
    limits = ("view_distance", "simulation_distance")
    settings = re.sub(r"(?m)^(view_distance|simulation_distance)[ \t]*=.*$",
                      rf"\1 = {PLAYER_DISTANCE}", section[1])
    text = text[:section.start(1)] + settings + text[section.end(1):]
    config = tomllib.loads(text)["networking"]["java"]
    if any(config.get(key) != PLAYER_DISTANCE for key in limits):
        raise RuntimeError(f"Could not set the Java player distances in {path}")
    path.write_text(text)


def fabric_command(java):
    return [java, "-Xms384m", "-Xmx1200m", "-XX:ActiveProcessorCount=4",
            "-jar", "fabric-server.jar", "nogui"]


def verify_fabric_template(directory):
    workspace = Path(__file__).resolve().parents[1]
    expected = {}
    paths = [workspace / name for name in ("aot-artifacts.lock", "content-artifacts.lock")]
    for lock in paths:
        for line in lock.read_text().splitlines():
            role, path, digest, _ = line.split()
            if role in {"clumps", "farmers-delight", "tech-reborn", "fabric-api"}:
                expected[Path(path).name] = digest
    jars = {path.name: path for path in (directory / "mods").glob("*.jar")}
    if jars.keys() != expected.keys():
        raise RuntimeError(f"Expected exactly the pinned Fabric profile in {directory / 'mods'}")
    for name, path in jars.items():
        with path.open("rb") as jar:
            digest = hashlib.file_digest(jar, "sha256").hexdigest()
        if digest != expected[name]:
            raise RuntimeError(f"Unexpected SHA-256 for {path}")


def make_world(options, lines, directory):
    copy_entries(
        options.fabric_template, directory, FABRIC_FILES,
    )
    fabric_properties(directory / "server.properties", free_port(), bool(options.client_command))
    log = directory / "prepare.log"
    with launch(fabric_command(options.java), directory, log) as process:
        wait_for(process, log, lambda report: "Done (" in report, 120)
        if FABRIC_READY not in log.read_text():
            raise RuntimeError(f"Expected the pinned Minecraft and Fabric Loader. Log: {log}")
        response(process, log, "tick freeze", r"The game is frozen")
        response(process, log, "forceload add 1 1", r"Marked chunk")
        response(process, log, "gamerule random_tick_speed 0", r"Game rule")
        response(process, log, "gamerule spawn_mobs false", r"Game rule")
        commands = []
        if options.client_command:
            end_x = 13 if options.players == 2 else 9
            end_z = 82 if options.moving else 9
            if options.moving:
                response(process, log, f"forceload add 7 16 {end_x} {end_z}", r"Marked \d+ chunks")
                deadline = time.monotonic() + 15
                for z in range(16, end_z + 1, 16):
                    while response(process, log, f"execute if loaded 7 149 {z}",
                                   r"Test (passed|failed)")[1] == "failed":
                        if time.monotonic() >= deadline:
                            raise RuntimeError(f"The walking lane did not load. Log: {log}")
            response(process, log, f"fill 7 149 7 {end_x} 149 {end_z} minecraft:stone",
                     r"Successfully filled \d+ block")
            if options.moving:
                response(process, log, f"forceload remove 7 16 {end_x} {end_z}", r"Unmarked \d+ chunks")
            response(process, log, "setworldspawn 8 150 8", r"Set the world spawn")
        for y, z in locations(lines):
            commands.extend([
                f"setblock 2 {y} {z} techreborn:solid_fuel_generator"
                "{BurnTime:60000,TotalBurnTime:60000}",
                f"fill 3 {y} {z} 10 {y} {z} techreborn:tin_cable",
                f"setblock 11 {y} {z} techreborn:low_voltage_su[facing=east]",
            ])
        commands.append("time query gametime")
        response(process, log, "\n".join(commands), r"The game time is (\d+) tick", 90)
        if "Unknown or incomplete command" in log.read_text():
            raise RuntimeError(f"Invalid setup command. Log: {log}")
        measured, _ = energy_snapshot(process, log, lines)
        if any(measured.values()):
            raise RuntimeError(f"Nonzero energy in the frozen Fabric snapshot. Log: {log}")


def energy_snapshot(process, log, lines):
    points = locations(lines)
    commands = [f"data get block 11 {y} {z} PowerAcceptor.energy" for y, z in points]
    commands.append("time query gametime")
    offset = log.stat().st_size
    time_line = response(process, log, "\n".join(commands), r"The game time is (\d+) tick")
    report = log.read_bytes()[offset:].decode(errors="replace")
    matches = re.findall(r"11, (\d+), (\d+).*?has the following block data: (\d+)L",
                         ANSI.sub("", report))
    measured = {(int(y), int(z)): int(value) for y, z, value in matches}
    if len(matches) != lines or measured.keys() != set(points):
        raise RuntimeError(f"A destination did not report its energy. Log: {log}")
    return measured, int(time_line[1])


def tick_report(text):
    text = ANSI.sub("", text)
    mean = re.search(r"Average time per tick: ([\d.]+)ms", text)
    percentiles = PERCENTILES.search(text)
    if mean and percentiles:
        return {
            "mspt": float(mean[1]),
            "p50_ms": float(percentiles[1]),
            "p95_ms": float(percentiles[2]),
            "p99_ms": float(percentiles[3]),
            "tick_samples": int(percentiles[4]),
        }
    return None


def measure(options, engine, snapshot, lines, run):
    port = free_port()
    if engine == "pumpkin":
        copy_entries(
            options.native_template, run,
            [".aot-cache", "mods", "plugins", "pumpkin.toml"],
        )
        if options.client_command:
            configure_pumpkin_player(run / "pumpkin.toml")
        world = "cooking-pot-test-world"
        command = [options.launcher, "run-content-aot", run, options.host, str(port), "--reload"]
        ready = "FABRIC_EXPERIMENT_READY"
    else:
        copy_entries(snapshot, run, FABRIC_FILES)
        fabric_properties(run / "server.properties", port, bool(options.client_command))
        world = "world"
        command = fabric_command(options.java)
        ready = "Done ("
    shutil.copytree(snapshot / "world", run / world, ignore=shutil.ignore_patterns("session.lock"))
    log = run / "measurement.log"
    launch_time = time.monotonic()
    with launch(command, run, log) as process, ExitStack() as clients:
        wait_for(process, log, lambda report: ready in report, 120)
        ready_seconds = time.monotonic() - launch_time
        if engine == "pumpkin":
            expected = 7 if options.command_blocker else 6
            maps = Path(f"/proc/{process.pid}/maps").read_text()
            startup = log.read_text()
            modules = {line.rsplit(maxsplit=1)[-1] for line in maps.splitlines()
                       if line.endswith("/module.so")}
            if len(modules) != expected or "libjvm" in maps or "libjli" in maps or (
                "cache hit: false" in startup or "Módulo AOT compilado" in startup
                or options.command_blocker and "Loaded CommandBlocker" not in startup
            ):
                raise RuntimeError(f"Expected {expected} warm native modules. Log: {log}")
        connected = {}
        staging = {}
        if options.client_command:
            for index, name in enumerate(PLAYERS[:options.players]):
                peer = PLAYERS[1 - index] if options.players == 2 else ""
                client, client_log = clients.enter_context(
                    launch_client(options.client_command, port, name, run / name, options.moving, peer)
                )
                connected[name] = client, client_log
                wait_for(client, client_log, lambda text: "PUMPKIN_PROBE_CHUNK_READY" in text, 120)
                x, y, z = staging[name] = (8.5 + 4 * index, 150, STAGING_Z)
                response(process, log, f"tp {name} {x} {y} {z} 0 0", r"Teleported")
                wait_for(client, client_log, lambda text: "PUMPKIN_BENCHMARK_VIEW_READY 49" in text, 90)
            if options.players == 2:
                check_peer_reports(connected, "VISIBLE")
        time.sleep(options.settle)
        if connected:
            check_players(process, log, connected)
        response(process, log, "tick freeze", r"The game is frozen")
        before, before_tick = energy_snapshot(process, log, lines)
        response(process, log, "tick unfreeze", r"The game is running normally")
        if options.moving:
            teleports = []
            for name, (x, y, _) in staging.items():
                observed = player_position(process, log, name)
                if observed != staging[name]:
                    raise RuntimeError(f"{name} moved before the start: {observed}. Log: {log}")
                teleports.append(f"tp {name} {x} {y} {WALK_START_Z} 0 0")
            response(process, log, "\n".join(teleports), fr"Teleported {next(reversed(staging))} ")

        samples = []
        start = time.monotonic()
        cpu_before = cpu_ticks(process.pid)
        for second in range(1, options.seconds + 1):
            time.sleep(max(0, start + second - time.monotonic()))
            rss, peak = memory_kib(process.pid)
            samples.append(rss)
        elapsed = time.monotonic() - start
        cpu_seconds = (cpu_ticks(process.pid) - cpu_before) / os.sysconf("SC_CLK_TCK")
        distances = {}
        if options.moving:
            for name, start_pos in staging.items():
                try:
                    distances[name] = walked_distance(start_pos, player_position(process, log, name))
                except ValueError as error:
                    raise RuntimeError(f"{name}: {error}. Log: {log}") from error
        offset = log.stat().st_size
        send(process, "tick query")
        timing = wait_for(process, log, tick_report, 20, offset)
        response(process, log, "tick freeze", r"The game is frozen")
        after, after_tick = energy_snapshot(process, log, lines)
        if connected:
            check_players(process, log, connected)
        if options.players == 2 and options.moving:
            check_peer_reports(connected, "MOVED")
        ticks = after_tick - before_tick
        increments = [after[point] - value for point, value in before.items()]
        if ticks < options.seconds * 10 or any(value != ticks * 10 for value in increments):
            raise RuntimeError(f"Unexpected energy increments {increments} over {ticks} ticks. Log: {log}")
    return {
        **timing,
        "engine": engine,
        "players": len(connected),
        "walked_blocks": distances,
        "native_modules": expected if engine == "pumpkin" else 0,
        "lines": lines,
        "cables": lines * 8,
        "game_ticks_between_snapshots": ticks,
        "energy_added_per_destination": increments[0] if increments else None,
        "elapsed_seconds": elapsed,
        "ready_seconds": ready_seconds,
        "median_rss_mib": statistics.median(samples) / 1024,
        "peak_rss_mib": peak / 1024,
        "cpu_percent_of_one_core": 100 * cpu_seconds / elapsed,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("java", "launcher", "host", "fabric-template", "native-template", "work"):
        parser.add_argument(f"--{option}", type=lambda value: Path(value).resolve(), required=True)
    parser.add_argument("--client-command", type=lambda value: Path(value).resolve(),
                        help="executable that connects the Fabric probe client; passed port and username")
    parser.add_argument("--players", type=int, choices=(1, 2),
                        help="number of Fabric clients; defaults to one with --client-command")
    parser.add_argument("--moving", action="store_true",
                        help="measure clients walking along parallel lanes")
    parser.add_argument("--command-blocker", action="store_true",
                        help="require CommandBlocker and seven warm native modules in Pumpkin")
    parser.add_argument("--rounds", type=int, default=3)
    parser.add_argument("--settle", type=int, default=8)
    parser.add_argument("--seconds", type=int, default=10)
    parser.add_argument("--lines", type=int, default=64)
    options = parser.parse_args()
    if not 1 <= options.lines <= 64 or options.rounds < 1:
        parser.error("Use 1 to 64 networks and at least one round")
    if options.seconds < 5 or options.settle < 5:
        parser.error("Use at least five seconds for stabilization and measurement")
    if options.client_command and not (options.client_command.is_file()
                                       and os.access(options.client_command, os.X_OK)):
        parser.error("--client-command must name an executable file")
    if not options.client_command and (options.players or options.moving):
        parser.error("--players and --moving require --client-command")
    if options.moving and options.seconds > 15:
        parser.error("Use at most 15 seconds for the walking lanes")
    options.players = (options.players or 1) if options.client_command else 0
    verify_fabric_template(options.fabric_template)
    options.work.mkdir()
    snapshots = {lines: options.work / f"snapshot-{lines}" for lines in (0, options.lines)}
    for lines, snapshot in snapshots.items():
        make_world(options, lines, snapshot)
    order = [(engine, lines) for lines in snapshots for engine in ("pumpkin", "fabric")]
    records = []
    for round_number in range(options.rounds):
        rotation = round_number % len(order)
        for engine, lines in order[rotation:] + order[:rotation]:
            run = options.work / f"{round_number + 1}-{engine}-{lines}"
            result = measure(options, engine, snapshots[lines], lines, run)
            records.append({**result, "round": round_number + 1})
    print(json.dumps({"linux": platform.release(), "cpus": sorted(os.sched_getaffinity(0)),
                      "seconds": options.seconds,
                      "settle_seconds": options.settle, "records": records}, indent=2))


if __name__ == "__main__":
    main()

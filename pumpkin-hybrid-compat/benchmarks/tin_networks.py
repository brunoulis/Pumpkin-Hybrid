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

PLAYER = "PumpkinBench"
PLAYER_DISTANCE = 5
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
    env = {**os.environ, "RAYON_NUM_THREADS": "4", "NO_COLOR": "1"}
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
def launch_client(command, port, directory):
    log = directory / "client.log"
    with log.open("x") as out, subprocess.Popen(
        [command, str(port), PLAYER], cwd=directory, stdin=subprocess.DEVNULL,
        stdout=out, stderr=subprocess.STDOUT, start_new_session=True,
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


def check_player(server, server_log, client, client_log):
    if client.poll() is not None:
        raise RuntimeError(f"Client exited with {client.returncode}. Log: {client_log}")
    roster = response(server, server_log, "list",
                      r"There are (\d+) of a max of \d+ players online: *([^\r\n]*)")
    if roster[1] != "1" or roster[2].strip() != PLAYER:
        raise RuntimeError(f"Expected only {PLAYER}. Received: {roster[0]}")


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
    expected = {"fabric-api-0.166.2+26.3.jar":
                "e8acacc7836f39237c83c2a664b039647ee36f93822797acc40cda44666002ea"}
    paths = [workspace / name for name in ("aot-artifacts.lock", "content-artifacts.lock")]
    for lock in paths:
        for line in lock.read_text().splitlines():
            role, path, digest, _ = line.split()
            if role in {"clumps", "farmers-delight", "tech-reborn"}:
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
            response(process, log, "fill 7 149 7 9 149 9 minecraft:stone",
                     r"Successfully filled 9 block")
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
            maps = Path(f"/proc/{process.pid}/maps").read_text()
            modules = {line.rsplit(maxsplit=1)[-1] for line in maps.splitlines()
                       if line.endswith("/module.so")}
            if len(modules) != 6 or "libjvm" in maps or "libjli" in maps or (
                "cache hit: false" in log.read_text() or "Módulo AOT compilado" in log.read_text()
            ):
                raise RuntimeError(f"Expected six warm native modules. Log: {log}")
        connected = None
        if options.client_command:
            connected = clients.enter_context(launch_client(options.client_command, port, run))
            client, client_log = connected
            wait_for(client, client_log, lambda text: "PUMPKIN_PROBE_CHUNK_READY" in text, 120)
            response(process, log, f"tp {PLAYER} 8.5 150 8.5", r"Teleported")
            wait_for(client, client_log, lambda text: "PUMPKIN_BENCHMARK_VIEW_READY 49" in text, 90)
        time.sleep(options.settle)
        if connected:
            check_player(process, log, *connected)
        response(process, log, "tick freeze", r"The game is frozen")
        before, before_tick = energy_snapshot(process, log, lines)
        response(process, log, "tick unfreeze", r"The game is running normally")

        samples = []
        start = time.monotonic()
        cpu_before = cpu_ticks(process.pid)
        for second in range(1, options.seconds + 1):
            time.sleep(max(0, start + second - time.monotonic()))
            rss, peak = memory_kib(process.pid)
            samples.append(rss)
        elapsed = time.monotonic() - start
        cpu_seconds = (cpu_ticks(process.pid) - cpu_before) / os.sysconf("SC_CLK_TCK")
        offset = log.stat().st_size
        send(process, "tick query")
        timing = wait_for(process, log, tick_report, 20, offset)
        response(process, log, "tick freeze", r"The game is frozen")
        after, after_tick = energy_snapshot(process, log, lines)
        if connected:
            check_player(process, log, *connected)
        ticks = after_tick - before_tick
        increments = [after[point] - value for point, value in before.items()]
        if ticks < options.seconds * 10 or any(value != ticks * 10 for value in increments):
            raise RuntimeError(f"Unexpected energy increments {increments} over {ticks} ticks. Log: {log}")
    return {
        **timing,
        "engine": engine,
        "players": int(connected is not None),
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

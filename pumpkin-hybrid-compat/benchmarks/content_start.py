"""Compare cold and warm startup of two Linux Pumpkin Hybrid builds."""

import argparse
import json
import os
from pathlib import Path
import shutil
import statistics
import subprocess
from time import monotonic

from idle import cpu_ticks, memory_kib, stop, wait_for
from tin_networks import free_port


def cache_snapshot(instance):
    cached = {}
    for path in (instance / ".aot-cache").glob("*/module.so"):
        info = path.stat()
        cached[str(path.resolve())] = (info.st_ino, info.st_mtime_ns, info.st_size)
    return cached


def measure(launcher, host, instance, log, expected_modules, warm):
    before = cache_snapshot(instance)
    if len(before) != (expected_modules if warm else 0):
        raise RuntimeError(f"Unexpected cache before startup in {instance}")
    env = {**os.environ, "RUST_LOG": "info", "RAYON_NUM_THREADS": "4"}
    if warm:
        env["PATH"] = ""
    command = [launcher, "run-content-aot", instance, host, str(free_port())]
    with log.open("xb") as output:
        start = monotonic()
        with subprocess.Popen(
            command, stdin=subprocess.PIPE, stdout=output, stderr=subprocess.STDOUT,
            cwd=instance, env=env, text=True,
        ) as process:
            try:
                wait_for(
                    process, log, lambda text: "FABRIC_EXPERIMENT_READY" in text,
                    90, poll_interval=0.01,
                )
                elapsed_ms = 1000 * (monotonic() - start)
                process_dir = Path("/proc") / str(process.pid)
                process_cpu_ms = cpu_ticks(process.pid) * 1000 / os.sysconf("SC_CLK_TCK")
                rss, peak = memory_kib(process.pid)
                io = dict(line.split(": ") for line in (process_dir / "io").read_text().splitlines())
                maps = (process_dir / "maps").read_text()
                modules = {
                    row.split(maxsplit=5)[5]
                    for row in maps.splitlines() if row.endswith("/module.so")
                }
            finally:
                stop(process)

    after = cache_snapshot(instance)
    if process.returncode or "Completed save!" not in log.read_text():
        raise RuntimeError(f"Server did not save cleanly. See {log}")
    if (
        len(modules) != expected_modules or modules != after.keys()
        or "libjvm" in maps or "libjli" in maps
        or (warm and before != after)
    ):
        raise RuntimeError(f"Unexpected native modules or JVM mapping. See {log}")
    return {
        "ms": round(elapsed_ms, 1),
        "cpu_ms": process_cpu_ms,
        "rss_kib": rss,
        "peak_rss_kib": peak,
        "read_calls": int(io["syscr"]),
        "read_bytes": int(io["rchar"]),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("instance", type=Path, help="prepared instance with a saved world")
    parser.add_argument("results", type=Path, help="new directory for trial instances and logs")
    for label in ("before", "after"):
        for binary in ("launcher", "host"):
            parser.add_argument(f"--{label}-{binary}", required=True, type=Path)
    parser.add_argument("--warm-rounds", default=9, type=int)
    parser.add_argument("--modules", default=11, type=int)
    args = parser.parse_args()
    if args.warm_rounds < 1 or args.modules < 1:
        parser.error("--warm-rounds and --modules must be positive")
    source = args.instance.resolve(strict=True)
    results = args.results.resolve()
    if results.is_relative_to(source):
        parser.error("results directory must be outside the source instance")
    results.mkdir()
    binaries = {
        label: (
            getattr(args, f"{label}_launcher").resolve(strict=True),
            getattr(args, f"{label}_host").resolve(strict=True),
        )
        for label in ("before", "after")
    }
    for label in binaries:
        shutil.copytree(source, results / label, ignore=shutil.ignore_patterns(".aot-cache"))

    report = {label: {"warm": []} for label in binaries}
    for index in range(args.warm_rounds + 1):
        labels = tuple(binaries) if index % 2 == 0 else tuple(reversed(binaries))
        for label in labels:
            sample = measure(
                *binaries[label], results / label, results / f"{label}-{index}.log",
                args.modules, warm=index > 0,
            )
            if index == 0:
                report[label]["cold"] = sample
            else:
                report[label]["warm"].append(sample)

    for samples in report.values():
        warm = samples["warm"]
        samples["warm_median"] = {
            key: statistics.median(sample[key] for sample in warm) for key in warm[0]
        }
    output = json.dumps(report, indent=2) + "\n"
    (results / "samples.json").write_text(output)
    print(output, end="")


if __name__ == "__main__":
    main()

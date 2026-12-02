"""Per-tick durations logged by the wasm-tick-recorder plugin (server_perf.py with TICKS).

tick_times.py <measure.log> [player]: from the player's join on, the percentiles, the slow
ticks (above p95) and where they fall in the 20-tick cycle. A periodic task shows up as one
residue (tick % 20) holding most slow ticks; random stalls spread over all 20.
"""
import collections, re, sys

log = open(sys.argv[1], errors="replace").read()
player = sys.argv[2] if len(sys.argv) > 2 else "PumpkinBench"
log = log[max(0, log.find(player)):]
ticks = {}
for first, values in re.findall(r"TICKS (\d+) ([\d,]+)", log):
    for i, value in enumerate(values.split(",")):
        ticks[int(first) + i] = int(value) / 1000
if not ticks:
    sys.exit("no TICKS lines after the join")
times = sorted(ticks.values())
pct = lambda p: times[min(len(times) - 1, int(p * len(times)))]
print(f"ticks {len(times)}  mean {sum(times) / len(times):.2f}  p50 {pct(.5):.2f}  p95 {pct(.95):.2f}"
      f"  p99 {pct(.99):.2f}  max {times[-1]:.2f} ms")
slow = sorted(t for t, d in ticks.items() if d > 2 * pct(.5))
by_residue = collections.Counter(t % 20 for t in slow)
print(f"slow ticks {len(slow)} (> 2 x p50); by tick % 20:",
      " ".join(f"{r}:{by_residue[r]}" for r in range(20)))
gaps = collections.Counter(b - a for a, b in zip(slow, slow[1:]))
print("commonest gaps between slow ticks:", gaps.most_common(8))
print("slowest:", ", ".join(f"#{t} {ticks[t]:.1f}" for t in sorted(ticks, key=ticks.get)[-10:]))

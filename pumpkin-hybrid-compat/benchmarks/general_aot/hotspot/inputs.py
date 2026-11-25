"""Inputs for Bits.java and bits.c: special values, ranges and raw bit patterns."""
import math, random, struct, sys
random.seed(int(sys.argv[2]) if len(sys.argv) > 2 else 1)
def b(d): return struct.unpack('<Q', struct.pack('<d', d))[0]
special = [0.0, -0.0, 1.0, -1.0, 0.5, 2.0, 10.0, math.pi, -math.pi, math.pi / 2, math.pi / 4, math.e,
           float('inf'), float('-inf'), float('nan'), 5e-324, 2.2250738585072014e-308, 1.7976931348623157e308,
           1e-300, 1e300, 709.78, 709.79, -745.13, -745.14, 1e22, 1e100, 3.0, -3.0, 0.1, 1e-8, 1e-20]
xs = special + [random.uniform(-10, 10) for _ in range(30000)] + [random.uniform(-1e6, 1e6) for _ in range(10000)] \
    + [random.uniform(-1, 1) * 10 ** random.uniform(-320, 308) for _ in range(30000)]
ws = [b(x) for x in xs] + [random.getrandbits(64) for _ in range(30000)]
ys = [b(y) for y in special] + [b(random.uniform(-4, 4)) for _ in range(40000)] + [random.getrandbits(64) for _ in range(20000)]
ys += [b(float(random.randint(-30, 30))) for _ in range(20000)]
with open(sys.argv[1], 'w') as f:
    for i, w in enumerate(ws):
        f.write(f'{w:x} {ys[i % len(ys)]:x}\n')

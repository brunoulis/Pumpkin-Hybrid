"""Cases for NumbersCheck: numbers.py <manifest.tsv> <cases.tsv>."""
import random, sys
manifest, out = sys.argv[1], sys.argv[2]
rng = random.Random(1127)
tok = lambda s: 's' + s.encode().hex()
digits = [chr(c + d) for c in (0x30, 0x660, 0x6f0, 0x966, 0xff10, 0x1c50, 0xabf0) for d in range(10)]
ints = ['', '+', '-', '0', '-0', '+0', '007', '2147483647', '2147483648', '-2147483648', '-2147483649',
        '99999999999', ' 1', '1 ', '1_000', '0x10', '١٢٣', '-٩', '１２３', '12a', 'a', '٠', '+-1', '--1']
for _ in range(3000):
    n = rng.randint(1, 12)
    s = ''.join(rng.choice(digits if rng.random() < .3 else '0123456789') for _ in range(n))
    if rng.random() < .3: s = rng.choice('+-') + s
    if rng.random() < .05: s = s[:rng.randint(0, len(s))] + rng.choice('x .e') + s[rng.randint(0, len(s)):]
    ints.append(s)
doubles = ['', ' ', '.', 'e5', '1e', '1e+', '0x', '0x1', '0x1p', '0x.p1', 'NaN', '-NaN', '+Infinity', 'Infinity',
           '-Infinity', 'infinity', 'nan', 'Inf', '1d', '1D', '1f', '1F', '1ff', '1.5e-3d', ' \t2.5\n', ' 1',
           '0x1.8p3', '-0x1.fffffffffffffp1023', '0x1p-1074', '0x1p-1075', '0X.8P1F', '1e400', '-1e400', '4.9e-324',
           '2.4703282292062327e-324', '2.4703282292062328e-324', '1.7976931348623157e308', '1.7976931348623159e308',
           '-0', '-0.0', '00.00', '1.', '.5', '1e0001', '1e-0', '123456789012345678901234567890', '0.1', '0.5',
           '0.35', '0.9', '0.15', '0.6', '0.3', '0.8', '0.2', '1_0', '1e5.5', '1..2', '+.5e+5', '١']
for _ in range(4000):
    mantissa = ''.join(rng.choice('0123456789') for _ in range(rng.randint(0, 25)))
    if rng.random() < .7:
        k = rng.randint(0, len(mantissa))
        mantissa = mantissa[:k] + '.' + mantissa[k:]
    s = mantissa
    if rng.random() < .5: s += rng.choice('eE') + rng.choice(['', '+', '-']) + str(rng.randint(0, 400))
    if rng.random() < .1: s += rng.choice('fFdD')
    if rng.random() < .3: s = rng.choice('+-') + s
    if rng.random() < .1: s = ' ' * rng.randint(1, 2) + s + '\t'
    doubles.append(s)
for _ in range(500):
    s = '0x' + ''.join(rng.choice('0123456789abcdefABCDEF') for _ in range(rng.randint(0, 16)))
    if rng.random() < .6: s += '.' + ''.join(rng.choice('0123456789abcdef') for _ in range(rng.randint(0, 6)))
    if rng.random() < .9: s += rng.choice('pP') + rng.choice(['', '+', '-']) + str(rng.randint(0, 1100))
    doubles.append(rng.choice(['', '-', '+']) + s)
splits = []
for _ in range(1500):
    s = ''.join(rng.choice('ab:=, #') for _ in range(rng.randint(0, 12)))
    splits.append((s, rng.choice([':', '=', ',', ' #', '#', '\\.', '=#', '\\|', '[:]', ',=']), rng.choice([-1, 0, 1, 2, 3, 5])))
splits += [('a=b=c', '=', 2), ('', '=', 2), ('=', '=', 2), ('a', '=', 2), ('==', '=', 0), ('==', '=', -1),
           ('MaximumDepth=8 #Higher', '=', 2), ('8 #Higher means', ' #', 0)]
lines = []
for row in open(manifest):
    symbol, cls, name, desc = row.rstrip('\n').split('\t')
    if name == 'parseInt': lines += [f'{symbol}\t{tok(s)}' for s in ints]
    elif name == 'parseDouble': lines += [f'{symbol}\t{tok(s)}' for s in doubles]
    elif name == 'split': lines += [f'{symbol}\t{tok(s)},{tok(r)},{l & (1 << 64) - 1:x}' for s, r, l in splits]
    elif name == 'builderEmpty': lines += [f'{symbol}\t{tok(s)}' for s in ['', 'a', ' ']]
open(out, 'w').write('\n'.join(lines) + '\n')
print(len(lines), 'cases')

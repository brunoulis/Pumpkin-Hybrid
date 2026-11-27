"""Cases for ModelsCheck: models.py <manifest.tsv> <cases.tsv>."""
import random, sys
manifest, out = sys.argv[1], sys.argv[2]
rng = random.Random(1127)
lines = []
for row in open(manifest):
    symbol, cls, name, desc = row.rstrip('\n').split('\t')
    if name == 'identitySet':
        lines += [f'{symbol}\t{n:x},{p:x}' for n in (0, 1, 7, 8, 9, 16, 17, 33, 39) for p in (0, 3, 49)]
    elif name == 'lists':
        lines += [f'{symbol}\t{rng.randint(0, 99999):x},{n:x}' for n in range(0, 60, 3) for _ in range(3)]
    elif name == 'sum':
        lines += [f'{symbol}\t{n:x}' for n in range(30)]
open(out, 'w').write('\n'.join(lines) + '\n')
print(len(lines), 'cases')

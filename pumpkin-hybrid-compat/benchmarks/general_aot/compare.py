import sys, collections
manifest = {r.split('\t')[0]: r.rstrip('\n').split('\t') for r in open(sys.argv[1])}
java = [l.rstrip('\n').split('\t') for l in open(sys.argv[2])]
native = [l.rstrip('\n').split('\t') for l in open(sys.argv[3])]
def canon(ret, outcome):
    # The server calls a case made follow its value: `ok:hex;call|call`.
    outcome, _, calls = outcome.partition(';')
    if not outcome.startswith('ok:'): return outcome + ';' + calls
    v = int(outcome[3:], 16)
    if ret == 'F' and (v & 0x7f800000) == 0x7f800000 and v & 0x7fffff: return 'NaN'
    if ret == 'D' and (v >> 52 & 0x7ff) == 0x7ff and v & ((1 << 52) - 1): return 'NaN'
    return outcome + ';' + calls
methods, bad, skipped, cases, arena = set(), collections.defaultdict(list), set(), 0, set()
n = {(s, a): o for s, a, o in native}
for s, a, o in java:
    if o == 'skip': skipped.add(s); continue
    # A native skip, with the server calls made before it, is never compared.
    if n.get((s, a), '').partition(';')[0] == 'skip': arena.add(s); continue
    ret = manifest[s][3][-1]
    cases += 1; methods.add(s)
    if canon(ret, o) != canon(ret, n.get((s, a), 'missing')): bad[s].append((a, o, n.get((s, a))))
ok = methods - set(bad)
print(f'arena-full cases skipped in {len(arena)} methods'); print(f'methods compared {len(methods)}, all cases equal {len(ok)}, differing {len(bad)}, skipped by the JVM {len(skipped - methods)}; cases {cases}')
for s, d in list(bad.items())[:10]:
    m = manifest[s]; print('DIFF', m[1], m[2], m[3], d[0])

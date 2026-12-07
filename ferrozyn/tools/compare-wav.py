#!/usr/bin/env python3
"""Compare two float32 stereo WAVs: peak, RMS difference, first divergence."""
import math, struct, sys

def load(path):
    d = open(path, 'rb').read()
    i = 12
    while i < len(d):
        cid, sz = d[i:i+4], struct.unpack('<I', d[i+4:i+8])[0]
        if cid == b'data':
            n = sz // 4
            return struct.unpack('<%df' % n, d[i+8:i+8+sz])
        i += 8 + sz
    raise SystemExit('no data chunk in ' + path)

a, b = load(sys.argv[1]), load(sys.argv[2])
tol = float(sys.argv[3]) if len(sys.argv) > 3 else 1e-4
n = min(len(a), len(b))
pa = max(abs(x) for x in a[:n]); pb = max(abs(x) for x in b[:n])
diff = [a[i] - b[i] for i in range(n)]
md = max(abs(x) for x in diff)
rd = math.sqrt(sum(x*x for x in diff) / n)
ra = math.sqrt(sum(x*x for x in a[:n]) / n) or 1e-30
first = next((i for i in range(n) if abs(diff[i]) > tol), None)
print(f'frames {len(a)//2} vs {len(b)//2}  peak {pa:.6f} vs {pb:.6f}')
print(f'max diff {md:.3g}  rms diff {rd:.3g} ({20*math.log10(rd/ra + 1e-30):.1f} dB rel)')
print('first > tol at frame', None if first is None else first // 2)

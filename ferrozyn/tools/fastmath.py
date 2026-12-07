#!/usr/bin/env python3
"""Rewrite constant-base `powf` calls in Rust sources into the forms the
-ffast-math reference computes (see engine/src/fastmath.rs):

    2.0f32.powf(x)  ->  crate::fastmath::pow2(x)
    C f32.powf(x)   ->  crate::fastmath::powc(<ln C as f32>, x)
"""
import math, re, struct, sys


def f32(x):
    return struct.unpack('<f', struct.pack('<f', x))[0]


def lit(x):
    # shortest decimal that round-trips to the same float
    for d in range(6, 12):
        t = '%.*g' % (d, x)
        if f32(float(t)) == x:
            break
    if 'e' not in t and '.' not in t:
        t += '.0'
    return t + '_f32'


def balanced(s, i):
    """s[i] == '('; return index after the matching ')'."""
    depth = 0
    for j in range(i, len(s)):
        if s[j] == '(':
            depth += 1
        elif s[j] == ')':
            depth -= 1
            if depth == 0:
                return j + 1
    raise ValueError('unbalanced')


pat = re.compile(r'(?<![0-9_.a-zA-Z])([0-9][0-9_]*\.[0-9_]+)f32\.powf\(')
for p in sys.argv[1:]:
    s = open(p).read()
    n = 0
    while True:
        m = pat.search(s)
        if not m:
            break
        c = float(m.group(1).replace('_', ''))
        end = balanced(s, m.end() - 1)
        arg = s[m.end():end - 1]
        if c == 2.0:
            rep = 'crate::fastmath::pow2(%s)' % arg
        else:
            rep = 'crate::fastmath::powc(%s, %s)' % (lit(f32(math.log(c))), arg)
        s = s[:m.start()] + rep + s[end:]
        n += 1
    open(p, 'w').write(s)
    print(p, n)

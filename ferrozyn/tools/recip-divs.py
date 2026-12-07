#!/usr/bin/env python3
"""Rewrite `x / 12.0` as `x * (1.0 / 12.0)` in Rust sources.

The reference engine is built with -ffast-math, under which GCC computes
every division by a floating-point constant as a multiplication by the
reciprocal. Comments are left alone, and so is a literal with a type
suffix (`2.0f32.powf(..)` is not a constant divisor). A following constant
factor is grouped with the reciprocal, `x * ((1.0 / 127.0) * 11.0)`, as
GCC's reassociation folds it.
"""
import re, sys

for p in sys.argv[1:]:
    s = open(p).read()
    out, n = [], 0
    for line in s.split('\n'):
        code, sep, comment = line.partition('//')
        new = re.sub(r'(?<!1\.0 )/ ([0-9_]+\.[0-9_]+)(?![0-9_.a-zA-Z])', r'* (1.0 / \1)', code)
        # GCC folds a constant chain: x / C1 * C2 is x * ((1/C1) * C2)
        new = re.sub(r'\* \(1\.0 / ([0-9_]+\.[0-9_]+)\) \* ([0-9_]+\.[0-9_]+)(?![0-9_.a-zA-Z(])',
                     r'* ((1.0 / \1) * \2)', new)
        n += new != code
        out.append(new + sep + comment)
    open(p, 'w').write('\n'.join(out))
    print(p, n)

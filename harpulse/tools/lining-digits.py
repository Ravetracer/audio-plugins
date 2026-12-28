#!/usr/bin/env python3
"""Makes a font's lining, equally wide digits its usual ones, which the window
cannot ask for: tools/lining-digits.py in.ttf out.ttf (needs fontTools)."""
import sys
from fontTools.ttLib import TTFont

font = TTFont(sys.argv[1])
gsub = font["GSUB"].table
swap = {}
for tag in ("lnum", "tnum"):
    step = {}
    for rec in gsub.FeatureList.FeatureRecord:
        if rec.FeatureTag == tag:
            for i in rec.Feature.LookupListIndex:
                for sub in gsub.LookupList.Lookup[i].SubTable:
                    sub = getattr(sub, "ExtSubTable", sub)
                    step.update(getattr(sub, "mapping", {}))
    swap = {k: step.get(v, v) for k, v in swap.items()} | {k: v for k, v in step.items() if k not in swap}
for table in font["cmap"].tables:
    for code in range(ord("0"), ord("9") + 1):
        if table.cmap.get(code) in swap:
            table.cmap[code] = swap[table.cmap[code]]
print({chr(c): font.getBestCmap()[c] for c in range(48, 58)})
font.save(sys.argv[2])

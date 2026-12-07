#!/usr/bin/env python3
"""Classify .xiz files by what they use, for picking comparison sets.

Prints one line per file: four flags (S = SUBsynth, P = PADsynth,
E = an instrument effect, K = kit mode), the file version and the path.
Zyn has written attributes in both orders over the years, so every
pattern accepts name-before-value and value-before-name.
"""
import gzip, re, sys, pathlib


def par(tag, name, value=r'[^"]*'):
    return (r'<%s (?:name="%s" value="(%s)"|value="(%s)" name="%s")'
            % (tag, name, value, value, name))


def yes(text, name):
    return bool(re.search(par('par_bool', name, 'yes'), text))


for p in sorted(pathlib.Path(sys.argv[1]).rglob('*.xiz')):
    raw = p.read_bytes()
    try:
        t = gzip.decompress(raw).decode('utf-8', 'replace')
    except OSError:
        t = raw.decode('utf-8', 'replace')
    items = re.findall(r'<INSTRUMENT_KIT_ITEM id="\d+">(.*?)</INSTRUMENT_KIT_ITEM>', t, re.S)
    sub = pad = False
    for it in items:
        if not yes(it, 'enabled'):
            continue
        sub |= yes(it, 'sub_enabled')
        pad |= yes(it, 'pad_enabled')
    m = re.search(r'<INSTRUMENT_EFFECTS>(.*?)</INSTRUMENT_EFFECTS>', t, re.S)
    efx = bool(m and re.search(r'<EFFECT>\s*' + par('par', 'type', '[1-9][0-9]*'), m.group(1)))
    kit = re.search(par('par', 'kit_mode', '[0-9]+'), t)
    kitmode = kit and (kit.group(1) or kit.group(2)) != '0'
    ver = re.search(r'version-major="(\d+)" version-minor="(\d+)" version-revision="(\d+)"', t) \
        or re.search(r'version-revision="(\d+)" version-minor="(\d+)" version-major="(\d+)"', t)
    v = '?'
    if ver:
        g = ver.groups()
        v = '.'.join(g if ver.re.pattern.startswith('version-major') else g[::-1])
    tags = ('S' if sub else '-') + ('P' if pad else '-') + ('E' if efx else '-') + ('K' if kitmode else '-')
    print(tags, v, p)

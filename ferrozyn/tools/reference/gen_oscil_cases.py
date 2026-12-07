#!/usr/bin/env python3
"""Writes the OscilGen / Resonance / waveShapeSmps test script.

    gen_oscil_cases.py > engine/tests/fixtures/oscil/cases.txt

The script is run by tools/reference/dump_oscil.cpp (C++ reference) and by
engine/tests/oscil.rs (the port); see dump_oscil.cpp for the ops.
"""

cases = []


def case(name, ops, n=256, sr=44100):
    cases.append((name, n, sr, ops))


# a few harmonics on top of the fundamental, some negative, some phased
HARM = ["hmag 1 100", "hphase 1 40", "hmag 2 30", "hmag 4 90", "hphase 4 100"]
SAW = ["set Pcurrentbasefunc 3", "set Pbasefuncpar 50"]

# defaults, at a realistic size
case("default", ["prepare", "get 440 0 1 100", "spectrum 0", "spectrum 1",
                 "basefunc", "params", "needprepare"], n=1024)
case("default_512_48k", ["prepare", "get 1000 0 7 5"], n=512, sr=48000)

# sine harmonics, every magnitude scale
for t in range(5):
    case(f"sine_magtype{t}", [f"set Phmagtype {t}"] + HARM +
         ["hmag 10 0", "hmag 127 127", "prepare", "get 330 0 3 9"])

# every base function at three shapes
for f in range(1, 17):
    for par in (64, 20, 110):
        ops = [f"set Pcurrentbasefunc {f}", f"set Pbasefuncpar {par}"] + HARM + \
              ["prepare", "spectrum 1", "basefunc"]
        if par == 64:
            ops.append("get 220 0 11 13")
        case(f"base{f}_par{par}", ops)

# base function modulation
for m, pars in ((1, (64, 64, 32)), (1, (100, 20, 90)), (2, (64, 64, 32)),
                (2, (30, 110, 5)), (3, (64, 64, 32)), (3, (120, 0, 127)),
                (4, (64, 64, 32)), (4, (10, 100, 70))):
    case(f"basemod{m}_{pars[0]}_{pars[1]}_{pars[2]}",
         SAW + HARM + [f"set Pbasefuncmodulation {m}",
                       f"set Pbasefuncmodulationpar1 {pars[0]}",
                       f"set Pbasefuncmodulationpar2 {pars[1]}",
                       f"set Pbasefuncmodulationpar3 {pars[2]}",
                       "prepare", "basefunc"])

# harmonic filters
for t in range(1, 15):
    for p1, p2 in ((30, 20), (90, 64), (64, 110), (127, 127), (0, 0)):
        case(f"filter{t}_{p1}_{p2}",
             SAW + [f"set Pfiltertype {t}", f"set Pfilterpar1 {p1}",
                    f"set Pfilterpar2 {p2}", "prepare"])

# lpsk at 1024: above bin ~257 the cubed denominator overflows float in the
# naive (-fcx-limited-range) complex division the reference is built with
case("filter14_1024", SAW + ["set Pfiltertype 14", "set Pfilterpar1 20",
                             "set Pfilterpar2 100", "prepare"], n=1024)

# spectrum adjust
for t in (1, 2, 3):
    for p in (20, 64, 100):
        case(f"sa{t}_{p}", SAW + HARM + [f"set Psatype {t}", f"set Psapar {p}",
                                         "prepare"])

# harmonic shift, before and after waveshaping/filtering
for s in (-40, -5, 5, 40):
    for first in (0, 1):
        case(f"shift{s}_{first}",
             SAW + ["set Pfiltertype 1", "set Pfilterpar1 70",
                    "set Pwaveshapingfunction 2", "set Pwaveshaping 80",
                    f"set Pharmonicshift {s}", f"set Pharmonicshiftfirst {first}",
                    "prepare"])

# waveshaping, every function
for f in range(1, 18):
    for d in (30, 64, 110):
        case(f"oscws{f}_{d}", SAW + HARM + [f"set Pwaveshapingfunction {f}",
                                            f"set Pwaveshaping {d}", "prepare"])

# filter before / after waveshaping
for b in (0, 1):
    case(f"filterws_{b}", SAW + ["set Pfiltertype 4", "set Pfilterpar1 40",
                                 "set Pwaveshapingfunction 1",
                                 "set Pwaveshaping 100",
                                 f"set Pfilterbeforews {b}", "prepare"])

# oscillator modulation
for m, pars in ((1, (64, 64, 32)), (1, (100, 10, 100)), (2, (64, 64, 32)),
                (2, (127, 90, 3)), (3, (64, 64, 32)), (3, (30, 40, 120)),
                (1, (39, 44, 67))):
    case(f"mod{m}_{pars[0]}_{pars[1]}_{pars[2]}",
         SAW + HARM + [f"set Pmodulation {m}", f"set Pmodulationpar1 {pars[0]}",
                       f"set Pmodulationpar2 {pars[1]}",
                       f"set Pmodulationpar3 {pars[2]}", "prepare"])

# an instrument's oscillator: user base function, "rev" modulation, low note
case("robot_v1", ["xmlload robot_v1.xml", "prepare", "get 32.7 0 1 100", "get 261.6 0 1 100"], n=1024, sr=48000)

# everything at once, at 1024
case("chain_1024", SAW + HARM + ["set Pbasefuncmodulation 2",
                                 "set Pfiltertype 10", "set Pfilterpar1 50",
                                 "set Pwaveshapingfunction 13",
                                 "set Pwaveshaping 90", "set Pmodulation 3",
                                 "set Psatype 1", "set Psapar 40",
                                 "set Pharmonicshift 3", "prepare",
                                 "get 261.6 0 5 6", "spectrum 0"], n=1024)

# adaptive harmonics
for a in range(1, 9):
    case(f"adaptive{a}", SAW + HARM + [f"set Padaptiveharmonics {a}", "prepare",
                                       "get 110 0 1 2", "get 440 0 1 2",
                                       "get 1760 0 1 2", "spectrum 0"])
for bf, pw, par in ((0, 100, 50), (255, 0, 100), (60, 200, 0), (200, 37, 77)):
    case(f"adaptive3_{bf}_{pw}_{par}",
         SAW + [f"set Padaptiveharmonics 3",
                f"set Padaptiveharmonicsbasefreq {bf}",
                f"set Padaptiveharmonicspower {pw}",
                f"set Padaptiveharmonicspar {par}",
                "get 80 0 1 2", "get 3000 0 1 2", "spectrum 0"])

# randomness: block type (outpos), phase, amplitude; several seeds each
for r in (0, 20, 63):
    case(f"rand_block{r}", SAW + [f"set Prand {r}", "get 440 0 12345 1",
                                  "get 440 0 777 2", "get 440 0 31337 3"])
for r in (65, 100, 127):
    case(f"rand_phase{r}", SAW + HARM + [f"set Prand {r}", "get 440 0 12345 1",
                                         "get 880 0 999 2", "get -1 0 5 3"])
for t in (1, 2):
    for p in (0, 64, 127):
        case(f"amprand{t}_{p}", SAW + HARM + ["set Prand 90",
                                              f"set Pamprandtype {t}",
                                              f"set Pamprandpower {p}",
                                              "get 300 0 4242 17",
                                              "get 2000 0 1 18"])

# 0 Hz: the band limit is (int)inf, INT_MIN on x86, so nothing passes
case("get_0hz", SAW + HARM + ["set Prand 100", "get 0 0 1 1", "get 0.05 0 1 1"])

# resonance applied through get()
case("res_get", SAW + ["res Penabled 1", "respattern 3", "ressmooth",
                       "res PmaxdB 60", "get 220 1 1 1", "get 880 1 1 1",
                       "get 880 0 1 1", "res Pprotectthefundamental 1",
                       "get 220 1 1 1", "res ctlcenter 1.7", "res ctlbw 0.6",
                       "get 330 1 1 1"])
case("res_get_1024", SAW + HARM + ["set Prand 110", "res Penabled 1",
                                   "respattern 11", "res Pcenterfreq 90",
                                   "res Poctavesfreq 30", "get 100 1 9 9",
                                   "get 5000 1 9 9"], n=1024)

# PADsynth use
case("pad", SAW + HARM + ["pad"] + SAW + HARM +
     ["set Padaptiveharmonics 2", "params", "get 440 0 1 1", "get -1 0 1 1",
      "get 440 1 1 1"])

# use-as-base, the user function and its modulation
case("useasbase", ["set Pcurrentbasefunc 5", "set Pbasefuncpar 30"] + HARM +
     ["set Pfiltertype 2", "prepare", "useasbase", "params", "prepare",
      "basefunc", "spectrum 1", "set Pbasefuncmodulation 2",
      "set Pbasefuncmodulationpar1 90", "prepare", "basefunc",
      "set Pbasefuncmodulationpar1 40", "prepare", "basefunc",
      "get 440 0 1 1"])

# convert to sine
case("convert2sine", SAW + HARM + ["set Pfiltertype 3", "set Pfilterpar1 50",
                                   "set Pwaveshapingfunction 1",
                                   "set Pwaveshaping 90", "prepare",
                                   "convert2sine", "params", "prepare",
                                   "get 440 0 1 1"])

# caching: what needPrepare sees and what it misses
case("caching", SAW + ["prepare", "needprepare", "set Pfiltertype 1",
                       "needprepare", "get 440 0 1 1", "needprepare",
                       "hmag 3 120", "needprepare", "get 440 0 1 1",
                       "prepare", "set Psatype 2", "needprepare",
                       "needprepare", "get 440 0 1 1",
                       "set Pharmonicshift 7", "needprepare",
                       "set Pmodulation 1", "needprepare",
                       "set Pwaveshapingfunction 1", "needprepare",
                       "get 440 0 1 1", "needprepare"])

# XML: C++ writes, C++ reads back; the Rust side reads the same file
case("xml_params", ["set Pcurrentbasefunc 7", "set Pbasefuncpar 99"] + HARM +
     ["hmag 0 64", "hphase 0 64", "hmag 60 10", "hphase 127 3",
      "set Phmagtype 2", "set Pbasefuncmodulation 3",
      "set Pbasefuncmodulationpar1 1", "set Pbasefuncmodulationpar2 2",
      "set Pbasefuncmodulationpar3 3", "set Pmodulation 2",
      "set Pmodulationpar1 4", "set Pmodulationpar2 5",
      "set Pmodulationpar3 6", "set Pwaveshaping 7",
      "set Pwaveshapingfunction 8", "set Pfiltertype 9",
      "set Pfilterpar1 10", "set Pfilterpar2 11", "set Pfilterbeforews 1",
      "set Psatype 2", "set Psapar 12", "set Prand 13", "set Pamprandtype 1",
      "set Pamprandpower 14", "set Pharmonicshift -15",
      "set Pharmonicshiftfirst 1", "set Padaptiveharmonics 4",
      "set Padaptiveharmonicsbasefreq 200",
      "set Padaptiveharmonicspower 150", "set Padaptiveharmonicspar 16",
      "params", "xml xml_params.xml", "defaults", "xmlload xml_params.xml",
      "params", "prepare"])
case("xml_userbase", ["set Pcurrentbasefunc 9", "set Pbasefuncpar 80"] + HARM +
     ["prepare", "useasbase", "xml xml_userbase.xml", "defaults",
      "xmlload xml_userbase.xml", "params", "prepare", "basefunc"])
case("xml_partial", SAW + HARM + ["hmag 6 99", "prepare",
                                  "xmlload xml_params.xml", "params",
                                  "prepare"])

# Resonance on its own
case("res_basic", ["resparams", "resresponse", "resfreqs", "resapply 100 220",
                   "res Penabled 1", "resapply 100 220", "respattern 5",
                   "resparams", "resresponse", "resapply 128 55",
                   "res PmaxdB 90", "res Pcenterfreq 20",
                   "res Poctavesfreq 127", "resfreqs", "resresponse",
                   "resapply 128 440", "res Pprotectthefundamental 1",
                   "res ctlcenter 0.5", "res ctlbw 2", "resresponse",
                   "resapply 128 440"])
case("res_smooth", ["respattern 9", "ressmooth", "resparams", "ressmooth",
                    "resparams"])
case("res_interp", ["respoint 0 10", "respoint 40 120", "respoint 41 5",
                    "respoint 100 90", "respoint 200 0", "resinterp 0",
                    "resparams", "respoint 0 64", "respoint 150 127",
                    "respoint 255 30", "resinterp 1", "resparams"])
for t in (0, 1, 2):
    case(f"res_random{t}", [f"resrandomize {t} {1000 + t}", "resparams",
                            f"resrandomize {t} 99", "resparams"])
case("res_xml", ["res Penabled 1", "respattern 17", "res PmaxdB 33",
                 "res Pcenterfreq 70", "res Poctavesfreq 12",
                 "res Pprotectthefundamental 1", "resxml res.xml",
                 "respattern 2", "res PmaxdB 1", "resxmlload res.xml",
                 "resparams", "res Penabled 0", "resxml res_off.xml"])

# waveShapeSmps on its own: every type over drives, offsets and parameters
for t in range(0, 18):
    ops = []
    for d in (0, 1, 40, 64, 100, 127):
        ops.append(f"ws {t} {d} 64 0")
    if t in (1, 7, 10, 14, 15, 16, 17):
        for of in (0, 30, 100, 127):
            ops.append(f"ws {t} 70 {of} 0")
    if t in (7, 10, 15):
        for fp in (1, 32, 64, 127):
            ops.append(f"ws {t} 70 64 {fp}")
        ops.append(f"ws {t} 90 20 50")
    case(f"wsmps{t}", ops)


for name, n, sr, ops in cases:
    print(f"case {name} {n} {sr}")
    for op in ops:
        print(f"  {op}")
    print("end")

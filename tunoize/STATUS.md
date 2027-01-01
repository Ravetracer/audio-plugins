# Tunoize — status

Version 0.1.0 (2027-01-01), the first release.

Works: the engine with its four bands, the eight stations, the noises, the scan
modes, 14 factory presets, the window on X11, win32 and Cocoa, CLAP and VST3 on
Linux, Windows and macOS, and an Audio Unit.

Checked:

| | |
|---|---|
| `tunoize-render --selftest` | 51 checks, Linux, Windows (wine) and macOS (arm64 and Rosetta) |
| `tunoize-snapshot --selftest` | 18 checks that work the window without a display, on the same systems |
| `auval -v aufx Tunz Rvtr` | passes on GitHub's runner |
| clap-validator 0.4.3 (lxndrbe) | Linux: 36 passed, 0 failed, 8 skipped |
| the real X11 window | opened under Xvfb, driven with xdotool |
| CPU | about 1 % of one core at 48 kHz |
| a moved needle | about 6 ms per frame at 1x |

Not checked: a real Windows machine, the win32 and Cocoa windows on a screen,
the VST3 and the Audio Unit in a DAW. The sound has been compared with recordings by spectrum and level.

The noise is not bit-identical across block sizes, because the order of the
random draws depends on how a block is split. At one block size it repeats.

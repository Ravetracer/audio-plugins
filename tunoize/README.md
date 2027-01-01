# Tunoize

**An old radio for your track.** Tunoize is an insert effect for a single track
or the master. It puts the music on the air and gives you the tuning knob: on a
station you hear the track, between the stations you hear everything else a
radio picks up.

![Tunoize](docs/images/window.png)

- **The dial is a mask.** Eight stations, each with a place, a width and a
  level. Bright is the track, dark is noise, and everything between is a fade.
  Drag them on the dial.
- **Four bands**: AM, short wave, FM and digital, each with its own noise and its own
  way of losing a station.
- **Eight noises, each with its level**: static, crackle, whistles that sweep as
  the needle crosses them, Morse, data streams, buzz, hum, and the dial's own
  scratching.
- **It tunes itself** if you like: sweep, back and forth, wander, or from
  station to station, in time with the song. Or automate Tune.
- **Mix** fades from the radio to the untouched track. At 0 % the track passes
  bit for bit.

Linux, Windows and macOS; CLAP and VST3, and an Audio Unit on macOS. Nothing in it is a recording: every sound is
computed.

## Build

    ./install.sh

needs CMake, a C++17 compiler, Cairo and X11, and `CLAP/` beside the plugin
folders (see the repository's `CLAUDE.md`). Or in the build container:

    ../devbox.sh bash -c 'cmake -S . -B build -G Ninja && ninja -C build'
    cmake --install build

The manual's source is [docs/manual.md](docs/manual.md); how it works and what
it was measured against is in [docs/PLAN.md](docs/PLAN.md).

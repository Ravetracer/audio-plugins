#!/bin/bash
# Renders demo tracks of instruments from ZynAddSubFX's bank into
# ../dist/demos/Ferrozyn/: each instrument plays a short phrase written for
# its kind (chords, a melody, a bass line) through ferrozyn-render, gets one
# linear gain towards -16 LUFS (backed off to keep the true peak under
# -1 dBTP; no compression, no limiting, as the other plugins' demos) and is
# encoded as a 256 kbps MP3, and as a 48 kHz / 16-bit FLAC with a
# manifest.json for the website (flac/, the layout of its demos/<slug>/).
# Runs inside the devbox:
#
#   ./devbox.sh tools/make-demos.sh
#
# Nothing is deleted: an older Ferrozyn demo folder is moved into
# dist/.retired/<time>/.
set -euo pipefail
cd "$(dirname "$0")/.."
banks=_dev_/zynaddsubfx/instruments/banks
dist="$(cd .. && pwd)/dist"
out="${dist}/demos/Ferrozyn"
work="build-plugin/demos"

# What each phrase is, for the website's manifest.
declare -A played=(
   [chords]="four held chords (Am, F, C, G), two seconds each"
   [keys]="four chords (Am, F, C, G), 1.5 s each, with a short melody over the last two"
   [lead]="a ten-note melody in A minor"
   [bass]="a sixteen-note bass line in eighths at 80 BPM"
)

# file in the bank | phrase | blurb
demos=(
   "Pads/0033-Synth Pad 1.xiz|chords|PADsynth: a wide, slowly breathing pad built from a harmonic profile."
   "Choir and Voice/0009-Choir Pad5.xiz|chords|SUBsynth: a choir made from filtered noise, one band per harmonic."
   "Strings/0010-Strings Pad1.xiz|chords|ADDsynth strings, detuned voices and a slow attack."
   "Rhodes/0001-DX Rhodes 1.xiz|keys|ADDsynth with phase modulation: an electric piano in the FM tradition."
   "Organ/0003-Organ 3.xiz|keys|An additive organ, drawbar-style harmonics."
   "Brass/0033-Analog Brass 1.xiz|lead|Analogue-style brass with a filter envelope."
   "Synth/0070-Solo Synth 1.xiz|lead|A monophonic lead with portamento and an effect chain."
   "Bass/0006-Analogue Bass.xiz|bass|A subtractive bass: saw, resonant low-pass, short envelope."
   "Bass/0033-Wah Bass.xiz|bass|A bass through an envelope-driven wah filter."
   "Plucked/0001-Plucked 1.xiz|keys|A plucked string."
)

for t in ffmpeg sox lame; do
   command -v "$t" >/dev/null || { echo "$t not found" >&2; exit 1; }
done
cargo build --release -q -p ferrozyn-render
mkdir -p "$work"

# The phrases, as --note pitch,velocity,on,off arguments (times in seconds).
phrase() {
   python3 - "$1" <<'PY'
import sys
kind = sys.argv[1]
notes = []
if kind in ("chords", "keys"):
    # Am - F - C - G, two seconds each (a beat faster for keys)
    chords = [(57, 60, 64, 69), (53, 57, 60, 65), (48, 55, 60, 64), (55, 59, 62, 67)]
    step = 2.0 if kind == "chords" else 1.5
    for i, ch in enumerate(chords):
        for j, p in enumerate(ch):
            notes.append((p, 88 - 6 * j, i * step, step * 0.95))
    if kind == "keys":
        # a short melody over the last two chords
        for k, p in enumerate((72, 71, 69, 67, 69, 71, 72)):
            notes.append((p, 96, 2 * step + k * step / 3.5, step / 3.7))
elif kind == "lead":
    line = [(69, .5), (72, .5), (76, 1.0), (74, .5), (72, .5), (71, .5), (72, .5),
            (69, 1.5), (67, .5), (69, 2.0)]
    t = 0.0
    for p, d in line:
        notes.append((p, 100, t, d * 0.98))
        t += d
elif kind == "bass":
    line = [33, 33, 45, 33, 29, 29, 41, 29, 36, 36, 48, 36, 31, 43, 31, 35]
    for i, p in enumerate(line):
        notes.append((p, 110 if i % 2 == 0 else 90, i * 0.375, 0.3))
# --note takes the note-off time, not the length.
print(" ".join(f"--note {p},{v},{s:.3f},{s + d:.3f}" for p, v, s, d in notes))
PY
}

if [ -e "$out" ]; then
   r="${dist}/.retired/$(date '+%Y%m%d-%H%M%S')"
   mkdir -p "$r" && mv "$out" "$r/"
   echo "    the previous demos are in ${r#"${dist}/"}"
fi
mkdir -p "$out/flac"
manifest=()
{
   echo "# Ferrozyn demos"
   echo
   echo "Instruments from ZynAddSubFX's bank, rendered by Ferrozyn's engine."
   echo "One gain per file towards -16 LUFS, true peak under -1 dBTP."
   echo
} > "${out}/README.md"

n=0
for d in "${demos[@]}"; do
   IFS='|' read -r file kind blurb <<<"$d"
   n=$((n + 1))
   inst="$(basename "$file" .xiz | sed 's/^[0-9]*-//')"
   base="$(printf '%02d' $n)-$(echo "$inst" | tr -c 'A-Za-z0-9\n' '-' | sed 's/--*/-/g; s/-$//')"
   [ -f "${banks}/${file}" ] || { echo "missing: ${file}" >&2; exit 1; }
   # shellcheck disable=SC2046
   target/release/ferrozyn-render "${work}/${base}.wav" --xiz "${banks}/${file}" \
      --rate 48000 --seconds 13 $(phrase "$kind") > /dev/null
   read -r loudness truepeak <<<"$(ffmpeg -nostats -hide_banner -i "${work}/${base}.wav" \
      -filter_complex ebur128=peak=true -f null - 2>&1 |
      awk '/Integrated loudness:/{s=1} s&&/^ *I: /{i=$2} /True peak:/{p=1} p&&/^ *Peak: /{t=$2} END{print i, t}')"
   gain="$(python3 -c "
i, t = float('$loudness'), float('$truepeak')
g = -16.0 - i
if t + g > -1.0:
    g = -1.0 - t
print(f'{g:.2f}')")"
   sox -V1 -D "${work}/${base}.wav" -t wav - gain "$gain" |
      lame --quiet -b 256 -m j -h - "${out}/${base}.mp3"
   sox -V1 -D "${work}/${base}.wav" -t wav - gain "$gain" |
      ffmpeg -nostats -hide_banner -loglevel error -i - -ar 48000 -ac 2 -sample_fmt s16 \
         -c:a flac -compression_level 8 "${out}/flac/${base}.flac"
   manifest+=("$(python3 -c '
import json, sys
f, inst, bank, played = sys.argv[1:]
print(json.dumps({"file": f, "title": inst, "preset": f"{inst} ({bank} bank)",
    "facts": f"The instrument {inst} from ZynAddSubFX'"'"'s {bank} bank, unchanged, playing "
             f"{played}. Ferrozyn'"'"'s engine, offline, 48 kHz.", }))' \
      "${base}.flac" "$inst" "$(dirname "$file")" "${played[$kind]}")")
   printf '    %-34s %+7s dB\n' "${base}.mp3" "$gain"
   printf -- '- **%s** (`%s`, bank "%s"): %s\n' "$inst" "${base}.mp3" "$(dirname "$file")" "$blurb" >> "${out}/README.md"
done
python3 -c 'import json, sys; print(json.dumps([json.loads(a) for a in sys.argv[1:]], indent=2, ensure_ascii=False))' \
   "${manifest[@]}" > "${out}/flac/manifest.json"
echo "==> ${out#"${dist}/"}"

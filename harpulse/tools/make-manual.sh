#!/bin/bash
# Builds the manual as PDF and HTML into dist/manuals/ of the repository
# (or the folder given), with the repository's shared manual.py and manual.css. The
# parameter table is asked of the built plugin, the preset list comes from
# the preset files. Runs inside the devbox:
#
#   ./devbox.sh tools/make-manual.sh [outdir]
set -euo pipefail
cd "$(dirname "$0")/.."
root="$(cd .. && pwd)"
out_dir="${1:-${root}/dist/manuals}"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
tools/bundle.sh > /dev/null
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
target/release/selftest build/Harpulse.clap --params > "${work}/params.md"
python3 - > "${work}/presets.md" <<'PY'
import glob, json
print("| Preset | What it is |\n|---|---|")
for f in sorted(glob.glob("plugin/presets/*.harpulse"), key=lambda f: int(f.split("/")[-1].split("-")[0])):
    p = json.load(open(f, encoding="utf-8"))
    print(f"| {p['name']} | {p['description']} |")
PY
mkdir -p "$out_dir"
base="Harpulse-${version}-Manual"
python3 "${root}/shared/tools/manual.py" --plugin Harpulse --display-name Harpulse --version "$version" \
   --source docs/manual.md --params "${work}/params.md" --params-brief "${work}/params.md" \
   --presets "${work}/presets.md" --css "${root}/shared/tools/manual.css" --out "${out_dir}/${base}.html"
wkhtmltopdf --quiet --page-size A4 --margin-top 16mm --margin-bottom 16mm --margin-left 16mm --margin-right 16mm \
   --encoding utf-8 --title "Harpulse ${version} — Manual" "${out_dir}/${base}.html" "${out_dir}/${base}.pdf"
ls -la "${out_dir}/${base}.pdf"

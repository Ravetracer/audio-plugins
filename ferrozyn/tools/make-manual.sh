#!/bin/bash
# Builds Ferrozyn's manual as PDF, and the HTML it was rendered from, into
# ../dist/manuals/ (or the folder given). The rendering is the repository's
# shared manual.py and manual.css, so it looks like the other manuals; the
# two generated sections come from here: the host parameters, read from
# plugin/src/lib.rs, and the instrument bank, read from the bank folder
# that ships. Runs inside the devbox:
#
#   ./devbox.sh tools/make-manual.sh [outdir]
set -euo pipefail
cd "$(dirname "$0")/.."
src="$PWD"
root="$(cd .. && pwd)"
shared_tools="${root}/shared/tools"
out_dir="${1:-${root}/dist/manuals}"
banks="_dev_/zynaddsubfx/instruments/banks"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

for tool in python3 wkhtmltopdf; do
   command -v "$tool" >/dev/null || { echo "${tool} not found -- cannot build the manual" >&2; exit 1; }
done
[ -d "$banks" ] || { echo "$banks is missing" >&2; exit 1; }

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# --- the host parameters, from the #[param(...)] attributes
{
   echo "| Id | Parameter | Range | Default |"
   echo "|---|---|---|---|"
   sed -n 's/.*#\[param(id = \([0-9]*\), name = "\([^"]*\)", range = "linear(\([^,]*\), \([^)]*\))", default = \([0-9.]*\)).*/| \1 | \2 | \3 to \4 | \5 |/p' \
      plugin/src/lib.rs
   echo
   echo "Each slot drives the parameters bound to it (section 11); a slot"
   echo "with nothing bound does nothing."
} > "${work}/params.md"
grep -q "^| 16 |" "${work}/params.md" || { echo "could not read the parameters from lib.rs" >&2; exit 1; }

# --- the bank, one row per bank folder; the engines each instrument uses
# come from tools/classify-xiz.py (S = SUBsynth, P = PADsynth)
python3 tools/classify-xiz.py "$banks" > "${work}/classes.txt"
python3 - "$banks" "${work}/classes.txt" > "${work}/banks.md" <<'PY'
import os, sys
root, classes = sys.argv[1], sys.argv[2]
count = {}
for line in open(classes, encoding="utf-8"):
    flags, _, path = line.rstrip("\n").split(" ", 2)
    bank = os.path.basename(os.path.dirname(path))
    n, s, p = count.get(bank, (0, 0, 0))
    count[bank] = (n + 1, s + (flags[0] == "S"), p + (flags[1] == "P"))
rows = []
for bank in sorted(count, key=str.lower):
    d = os.path.join(root, bank)
    notes = sorted(x for x in os.listdir(d) if not x.endswith(".xiz") and not x.startswith("."))
    rows.append((bank,) + count[bank] + (", ".join(notes),))
print("The bank that ships with Ferrozyn, by folder. *SUB* and *PAD* count the")
print("instruments that use SUBsynth or PADsynth (nearly all use ADDsynth);")
print("*Notes* are the files the bank's authors put beside their instruments.")
print()
print("| Bank | Instruments | SUB | PAD | Notes |")
print("|---|--:|--:|--:|---|")
for b, n, s, p, notes in rows:
    print(f"| {b} | {n} | {s} | {p} | {notes} |")
print()
print(f"{sum(r[1] for r in rows)} instruments in {len(rows)} banks.")
PY

mkdir -p "$out_dir"
base="Ferrozyn-${version}-Manual"
logo="${root}/_designs/plugincore-logo-horizontal-4000.png"
[ -f "$logo" ] || logo=""

python3 "${shared_tools}/manual.py" \
   --plugin Ferrozyn --display-name Ferrozyn --version "$version" \
   --source "${src}/docs/manual.md" \
   --params "${work}/params.md" --params-brief "${work}/params.md" \
   --presets "${work}/banks.md" \
   --css "${shared_tools}/manual.css" \
   ${logo:+--logo "$logo"} \
   --out "${out_dir}/${base}.html"

wkhtmltopdf --quiet --page-size A4 \
   --margin-top 16mm --margin-bottom 16mm --margin-left 16mm --margin-right 16mm \
   --encoding utf-8 --title "Ferrozyn ${version} — Manual" \
   "${out_dir}/${base}.html" "${out_dir}/${base}.pdf"

pages="$(pdfinfo "${out_dir}/${base}.pdf" 2>/dev/null | sed -n 's/^Pages: *//p')"
printf '    %-44s %s%s\n' "${base}.pdf" "$(du -h "${out_dir}/${base}.pdf" | cut -f1)" "${pages:+, ${pages} pages}"

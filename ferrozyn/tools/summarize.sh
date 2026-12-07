#!/bin/sh
# Bucket a batch-compare summary by match quality.
awk '{ v=$1+0; if ($1 ~ /FAIL/) f++; else if (v < -100) a++; else if (v < -80) b++; else if (v < -60) c++; else d++ }
     END { printf "<-100 dB: %d  -100..-80: %d  -80..-60: %d  >-60: %d  fail: %d\n", a, b, c, d, f }' "$1"

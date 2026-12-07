#!/usr/bin/env bash
#
# Runs a command inside Ferrozyn's build container, or opens a shell in it.
# The same pattern as the repository's ../devbox.sh, with a Rust image of its
# own (devbox/Dockerfile) and a persistent cargo home.
#
#   ./devbox.sh                        an interactive shell
#   ./devbox.sh cargo aura build --clap --release
#   ./devbox.sh --rebuild              rebuild the image, then a shell
#
# The repository is mounted at its own absolute path and the command runs in
# the folder it was started from, as the calling user. The container's home is
# a tmpfs and is thrown away on exit; the crate registry lives in
# .devbox-cache/cargo (gitignored) so it is downloaded once.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "${here}/.." && pwd)"
dockerfile="${here}/devbox/Dockerfile"
tag="ferrozyn-devbox:$(sha256sum "$dockerfile" | cut -c1-12)"

rebuild=0
if [ "${1:-}" = "--rebuild" ]; then
   rebuild=1
   shift
fi

if [ "$rebuild" = 1 ] || ! docker image inspect "$tag" >/dev/null 2>&1; then
   echo "==> building ${tag}" >&2
   docker build -t "$tag" "${here}/devbox" >&2
fi

case "$PWD" in
   "$repo"|"$repo"/*) workdir="$PWD" ;;
   *) workdir="$here" ;;
esac

mkdir -p "${here}/.devbox-cache/cargo"

tty=()
[ -t 0 ] && [ -t 1 ] && tty=(-it)

[ $# -eq 0 ] && set -- bash

exec docker run --rm "${tty[@]}" --init \
   --user "$(id -u):$(id -g)" \
   --tmpfs "/home/dev:uid=$(id -u),gid=$(id -g),mode=0755,exec,size=4g" \
   -v "${repo}:${repo}" \
   -e CARGO_HOME="${here}/.devbox-cache/cargo" \
   -w "$workdir" \
   "$tag" "$@"

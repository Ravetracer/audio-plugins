#!/usr/bin/env bash
#
# Runs a command inside Harpulse's build container, or opens a shell in it.
# Podman (rootless), not Docker.
#
#   ./devbox.sh                        an interactive shell
#   ./devbox.sh cargo test --release
#   ./devbox.sh --rebuild              rebuild the image, then a shell
#
# The repository is mounted at its own absolute path and the command runs in
# the folder it was started from, as the calling user. The container's home is
# a tmpfs and is thrown away on exit; the crate registry lives in
# .devbox-cache/cargo (gitignored) so it is downloaded once.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
repo="$(cd "${here}/.." && pwd -P)"
tag="localhost/harpulse-devbox:$(sha256sum "${here}/devbox/Dockerfile" | cut -c1-12)"

rebuild=0
if [ "${1:-}" = "--rebuild" ]; then
   rebuild=1
   shift
fi

if [ "$rebuild" = 1 ] || ! podman image exists "$tag"; then
   echo "==> building ${tag}" >&2
   podman build -t "$tag" "${here}/devbox" >&2
fi

cwd="$(pwd -P)"
case "$cwd" in
   "$repo"|"$repo"/*) workdir="$cwd" ;;
   *) workdir="$here" ;;
esac

mkdir -p "${here}/.devbox-cache/cargo"

tty=()
[ -t 0 ] && [ -t 1 ] && tty=(-it)

[ $# -eq 0 ] && set -- bash

# keep-id maps the container user onto the caller, so nothing written is owned
# by someone else; label=disable lets the mount be read without relabelling the
# repository under SELinux.
exec podman run --rm "${tty[@]}" --init \
   --userns=keep-id --user "$(id -u):$(id -g)" \
   --security-opt label=disable \
   --tmpfs "/home/dev:mode=1777,exec,size=4g" \
   -v "${repo}:${repo}" \
   -e HOME=/home/dev \
   -e CARGO_HOME="${here}/.devbox-cache/cargo" \
   -w "$workdir" \
   "$tag" "$@"

# Sourced: a fresh wine in the container's home, and `wine` to run things in it.
mkdir -p "$HOME/wine"
export WINEPREFIX="$HOME/wine/prefix" WINEDEBUG="${WINEDEBUG:--all}"
wine() { /usr/lib/wine/wine64 "$@"; }
wine wineboot -i > /dev/null 2>&1 || true

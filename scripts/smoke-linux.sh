#!/usr/bin/env bash
# Run under a private X display, e.g. xvfb-run -a scripts/smoke-linux.sh ...
set -euo pipefail
binary=$(realpath "$1")
home=$(mktemp -d)
export HOME="$home" XDG_DATA_HOME="$home/data" XDG_CACHE_HOME="$home/cache"
export XDG_CONFIG_HOME="$home/config" GDK_BACKEND=x11 LIBGL_ALWAYS_SOFTWARE=1
export DBUS_SESSION_BUS_ADDRESS="unix:path=$home/no-session"
cd "$home"
"$binary" --appimage-extract-and-run &
pid=$!
cleanup() {
    kill "$pid" 2>/dev/null || true
    wait "$pid" || true
    rm -rf "$home"
}
trap cleanup EXIT
for _ in {1..100}; do
    kill -0 "$pid"
    if [[ -s "$XDG_DATA_HOME/anitrack/anitrack.sqlite3" ]] && xdotool search --onlyvisible --name '^AniTrack$' >/dev/null; then
        sleep 1
        kill -0 "$pid"
        echo 'AniTrack opened with an isolated database.'
        exit 0
    fi
    sleep 0.2
done
echo 'AniTrack did not show a window' >&2
exit 1

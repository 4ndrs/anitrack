#!/usr/bin/env bash
# Run only under a private X display, e.g. xvfb-run -a scripts/smoke-linux.sh ...
set -euo pipefail
binary=$(realpath "$1")
home=$(mktemp -d)
export HOME="$home" XDG_DATA_HOME="$home/data" XDG_CACHE_HOME="$home/cache"
export XDG_CONFIG_HOME="$home/config" XDG_RUNTIME_DIR="$home"
export DBUS_SESSION_BUS_ADDRESS="unix:path=$home/no-session"
export SLINT_BACKEND=winit-software
unset WAYLAND_DISPLAY WAYLAND_SOCKET
cd "$home"
db="$XDG_DATA_HOME/anitrack/anitrack.sqlite3"
if [[ $binary == *.AppImage ]]; then
    "$binary" --appimage-extract-and-run &
else
    "$binary" &
fi
pid=$!
cleanup() {
    kill "$pid" 2>/dev/null || true
    wait "$pid" || true
    rm -rf "$home"
}
trap cleanup EXIT
for _ in {1..100}; do
    kill -0 "$pid"
    if window=$(xdotool search --onlyvisible --name '^AniTrack$'); then
        sleep 1
        kill -0 "$pid"
        if [[ $binary == *.AppImage ]]; then
            [[ -s $db ]] || { sleep 0.2; continue; }
            echo 'AniTrack opened with an isolated database.'
        else
            # The synthetic demo must leave the production database untouched.
            test ! -e "$db"
            timeout 5 xdotool windowfocus --sync "$window" key ctrl+w
            for _ in {1..50}; do
                if ! kill -0 "$pid" 2>/dev/null; then
                    wait "$pid"
                    test ! -e "$db"
                    echo 'The offline demo opened and closed with Ctrl+W.'
                    exit 0
                fi
                sleep 0.2
            done
            echo 'The offline demo did not exit on Ctrl+W' >&2
            exit 1
        fi
        exit 0
    fi
    sleep 0.2
done
echo 'AniTrack did not finish starting' >&2
exit 1

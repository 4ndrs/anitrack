#!/usr/bin/env bash
# Ubuntu 24.04 (GitHub-hosted runner)
set -euo pipefail
sudo apt-get update
sudo apt-get install -y --no-install-recommends \
    build-essential pkg-config libgtk-3-dev libwebkit2gtk-4.1-dev \
    libayatana-appindicator3-dev libxdo-dev libsqlite3-dev libdbus-1-dev \
    libssl-dev libudev-dev libasound2-dev desktop-file-utils patchelf \
    xvfb xauth xdotool

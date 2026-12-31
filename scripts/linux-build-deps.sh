#!/usr/bin/env bash
# Ubuntu 24.04 (GitHub-hosted runner)
set -euo pipefail
sudo apt-get update
sudo apt-get install -y --no-install-recommends \
    build-essential pkg-config libsqlite3-dev libdbus-1-dev libfontconfig1-dev \
    libx11-xcb1 libxcursor1 libxi6 libxrandr2 libxkbcommon-x11-0 fonts-dejavu-core \
    curl desktop-file-utils libglib2.0-bin xvfb xauth xdotool

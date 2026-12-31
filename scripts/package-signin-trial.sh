#!/bin/bash
# Build a separate, ad hoc signed development bundle for the local provider.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ $(uname -s) != Darwin || $# != 1 || $1 != /* || -e $1 || -L $1 ]]; then
    echo "On macOS, supply a new absolute path ending in .app" >&2
    exit 1
fi
app=$1
[[ $app == *.app ]]
cargo build --locked --features signin-trial --target-dir target
mkdir "$app"
mkdir -p "$app/Contents/MacOS"
install -m 755 target/debug/anitrack "$app/Contents/MacOS/anitrack-sealed-trial"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>AniTrack Sealed Trial</string>
  <key>CFBundleExecutable</key><string>anitrack-sealed-trial</string>
  <key>CFBundleIdentifier</key><string>dev.4ndrs.anitrack.sealedtrial</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>CFBundleURLTypes</key>
  <array><dict>
    <key>CFBundleURLName</key><string>dev.4ndrs.anitrack.sealedtrial</string>
    <key>CFBundleURLSchemes</key><array><string>dev.4ndrs.anitrack.sealedtrial</string></array>
  </dict></array>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - --timestamp=none "$app"
codesign --verify --strict "$app"

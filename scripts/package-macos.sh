#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname -s) == Darwin ]] || { echo "Use a macOS builder" >&2; exit 1; }
version=$(cargo pkgid --locked | sed 's/.*[#@]//')
mkdir -p target/packages
out="$PWD/target/packages/AniTrack-$version-$(uname -m).dmg"
stage=$(mktemp -d "$PWD/target/dmg.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT

dx bundle --desktop --release --locked --package-types macos --out-dir "$stage"
app="$stage/AniTrack.app"
bin="$app/Contents/MacOS/anitrack"
test -x "$bin"
plutil -lint "$app/Contents/Info.plist"
test "$(plutil -extract CFBundleIdentifier raw "$app/Contents/Info.plist")" = dev.4ndrs.anitrack
if otool -L "$bin" | grep -E '^[[:space:]]+(/opt/|/usr/local/|/Users/)'; then
    echo "Found a non-system dependency in the application" >&2
    exit 1
fi

python3 scripts/notices.py
mkdir -p "$app/Contents/Resources"
cp LICENSE target/packages/THIRD-PARTY-NOTICES.txt "$app/Contents/Resources/"

# Ad-hoc signing for personal builds. No Developer ID credentials or notarization.
codesign --force --sign - --timestamp=none "$app"
codesign --verify --deep --strict --verbose=2 "$app"
ln -s /Applications "$stage/Applications"
hdiutil create -ov -volname AniTrack -srcfolder "$stage" -format UDZO "$out"
hdiutil verify "$out"
echo "$out"

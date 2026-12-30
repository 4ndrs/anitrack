#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname -s) == Darwin ]] || { echo "Use a macOS builder" >&2; exit 1; }
version=$(cargo pkgid --locked | sed 's/.*[#@]//')
mkdir -p target/packages
out="$PWD/target/packages/AniTrack-$version-$(uname -m).dmg"
stage=$(mktemp -d "$PWD/target/dmg.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT

cargo build --locked --release --target-dir target
python3 scripts/notices.py
app="$stage/volume/AniTrack.app"
bin="$app/Contents/MacOS/anitrack"
resources="$app/Contents/Resources"
mkdir -p "$app/Contents/MacOS" "$resources"
install -m755 target/release/anitrack "$bin"
cp LICENSE target/packages/THIRD-PARTY-NOTICES.txt "$resources/"
iconset="$stage/AniTrack.iconset"
mkdir "$iconset"
for size in 16 32 128 256 512; do
    sips -Z "$size" packaging/icons/anitrack.png --out "$iconset/icon_${size}x$size.png" >/dev/null
    sips -Z "$((size * 2))" packaging/icons/anitrack.png --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$resources/AniTrack.icns"

plist="$app/Contents/Info.plist"
plutil -create xml1 "$plist"
plutil -insert CFBundleIdentifier -string dev.4ndrs.anitrack "$plist"
plutil -insert CFBundleName -string AniTrack "$plist"
plutil -insert CFBundleExecutable -string anitrack "$plist"
plutil -insert CFBundleIconFile -string AniTrack.icns "$plist"
plutil -insert CFBundlePackageType -string APPL "$plist"
plutil -insert CFBundleShortVersionString -string "$version" "$plist"
plutil -insert CFBundleVersion -string "$version" "$plist"
plutil -insert LSApplicationCategoryType -string public.app-category.entertainment "$plist"
plutil -insert NSHighResolutionCapable -bool YES "$plist"
if [[ -n ${ANITRACK_SIGNIN_PUBLIC_KEY:-} ]]; then
    plutil -insert CFBundleURLTypes -json \
        '[{"CFBundleURLName":"dev.4ndrs.anitrack","CFBundleURLSchemes":["dev.4ndrs.anitrack"]}]' "$plist"
    test "$(plutil -extract CFBundleURLTypes.0.CFBundleURLSchemes.0 raw "$plist")" = dev.4ndrs.anitrack
fi
plutil -lint "$plist"
test "$(plutil -extract CFBundleIdentifier raw "$plist")" = dev.4ndrs.anitrack
lipo "$bin" -verify_arch "$(uname -m)"
otool -L "$bin" > "$stage/dependencies"
if tail -n +2 "$stage/dependencies" | grep -Ev '^[[:space:]]+(/System/Library/|/usr/lib/)'; then
    echo "Found a non-system dependency in the application" >&2
    exit 1
fi

# Ad-hoc signing for personal builds. No Developer ID credentials or notarization.
codesign --force --sign - --timestamp=none "$app"
codesign --verify --deep --strict --verbose=2 "$app"
test "$("$bin" --version)" = "AniTrack $version"
ln -s /Applications "$stage/volume/Applications"
hdiutil create -ov -volname AniTrack -srcfolder "$stage/volume" -format UDZO "$out"
hdiutil verify "$out"
echo "$out"

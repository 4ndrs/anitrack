#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname -sm) == 'Linux x86_64' ]] || { echo "Use a Linux x86_64 builder" >&2; exit 1; }
version=$(cargo pkgid --locked | sed 's/.*[#@]//')
out="$PWD/target/packages/AniTrack-$version-x86_64.AppImage"
tools="$PWD/target/packaging-tools"
mkdir -p "$tools" target/packages
stage=$(mktemp -d "$PWD/target/appimage.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT

# Both upstream releases use rolling URLs. Never execute a changed download.
fetch() {
    local file="$tools/$1" url="$2" digest="$3"
    if [[ ! -f $file ]]; then
        curl --fail --location --retry 3 "$url" -o "$stage/$1"
        echo "$digest  $stage/$1" | sha256sum --check
        mv "$stage/$1" "$file"
    fi
    echo "$digest  $file" | sha256sum --check
}
fetch appimagetool https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage \
    e8c1169c4af66c3184d7ee110713d4be04befe671fa358e2c1591ee840553b03
fetch runtime https://github.com/AppImage/type2-runtime/releases/download/continuous/runtime-x86_64 \
    617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46
chmod +x "$tools/appimagetool"

dx build --desktop --release --locked
python3 scripts/notices.py
bin=target/dx/anitrack/release/linux/app/anitrack
app="$stage/AniTrack.AppDir"
install -Dm755 "$bin" "$app/usr/bin/anitrack"
install -Dm644 packaging/linux/anitrack.desktop "$app/anitrack.desktop"
install -Dm644 packaging/icons/anitrack.png "$app/anitrack.png"
ln -s usr/bin/anitrack "$app/AppRun"
ln -s anitrack.png "$app/.DirIcon"
desktop-file-validate "$app/anitrack.desktop"

# Use system WebKitGTK with its matching WebKitWebProcess and network helpers.
# libxdo's SONAME varies across distributions, so carry the build host's copy.
xdo=$(ldd "$bin" | awk '/libxdo\.so/ {print $3}')
[[ -f $xdo ]] || { echo "Could not locate libxdo" >&2; exit 1; }
install -Dm644 "$xdo" "$app/usr/lib/$(basename "$xdo")"
install -Dm644 packaging/linux/libxdo-COPYRIGHT "$app/usr/share/doc/libxdo/copyright"
install -Dm644 -t "$app/usr/share/doc/anitrack" LICENSE target/packages/THIRD-PARTY-NOTICES.txt
patchelf --set-rpath '$ORIGIN/../lib' "$app/usr/bin/anitrack"
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$tools/appimagetool" --runtime-file "$tools/runtime" "$app" "$stage/image"
install -m755 "$stage/image" "$out"
echo "$out"

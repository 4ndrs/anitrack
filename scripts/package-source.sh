#!/usr/bin/env bash
# Build from the same clean Git revision as the CI binaries.
set -euo pipefail
cd "$(dirname "$0")/.."
git diff --quiet HEAD -- || { echo "Commit tracked changes before packaging source" >&2; exit 1; }
version=$(cargo pkgid --locked | sed 's/.*[#@]//')
name="AniTrack-$version-source"
mkdir -p target/packages
out="$PWD/target/packages"
stage=$(mktemp -d "$PWD/target/source.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
mkdir "$stage/$name"
git archive HEAD | tar -xf - -C "$stage/$name"
cd "$stage/$name"
mkdir -p .cargo
cargo vendor --locked --versioned-dirs vendor > .cargo/config.toml
# Verify resolution and collect notices exclusively from the archive contents.
export CARGO_HOME="$stage/empty" CARGO_NET_OFFLINE=true
cargo metadata --frozen --format-version 1 > /dev/null
python3 scripts/notices.py
mv target/packages/THIRD-PARTY-NOTICES.txt .
cp LICENSE THIRD-PARTY-NOTICES.txt "$out/"
tar -C "$stage" --exclude="$name/target" -czf "$out/$name.tar.gz" "$name"

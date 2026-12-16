#!/usr/bin/env bash
# Install only in the GitHub runner's temporary directory.
set -euo pipefail
case "$(uname -sm)" in
    "Linux x86_64")
        target=x86_64-unknown-linux-gnu
        sha=3b69ca89fee16282f3486a87e5f0fa6e2eb3e44f4fc72f0ac38dae5b86a20dcb ;;
    "Darwin arm64")
        target=aarch64-apple-darwin
        sha=02c02abcd10349756dac85b6413c51b19dd9835392a1a367a7ad49f4f38ba55f ;;
    "Darwin x86_64")
        target=x86_64-apple-darwin
        sha=86a8cbe06e785a7a2bf0376d0948fd666c8e835f4744a8240dbe55237b4486b3 ;;
    *) exit 1 ;;
esac
dir="$RUNNER_TEMP/anitrack-dx"
mkdir -p "$dir"
cd "$dir"
curl -fsSL --retry 3 "https://github.com/DioxusLabs/dioxus/releases/download/v0.7.12/dx-$target.tar.gz" -o dx.tar.gz
echo "$sha  dx.tar.gz" | shasum -a 256 -c -
tar -xzf dx.tar.gz
exe=$(find . -type f -name dx -print)
test -x "$exe"
"$exe" --version
echo "$dir/$(dirname "$exe")" >> "$GITHUB_PATH"

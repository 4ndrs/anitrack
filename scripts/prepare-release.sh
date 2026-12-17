#!/usr/bin/env bash
# Prepare the version change. Create a signed tag and leave both pushes manual.
set -euo pipefail
cd "$(dirname "$0")/.."

if [[ $# != 1 || ! $1 =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    echo "Usage: $0 MAJOR.MINOR.PATCH (without v)" >&2
    exit 2
fi
version=$1
tag="v$version"
message="AniTrack $version"
if git show-ref --verify --quiet "refs/tags/$tag"; then
    echo "Local tag $tag already exists." >&2
    exit 1
fi
git diff --cached --quiet -- Cargo.toml Cargo.lock || {
    echo "Unstage Cargo.toml and Cargo.lock before preparing a release." >&2
    exit 1
}

python3 - "$version" <<'PY'
from pathlib import Path
import re
import subprocess
import sys


def original(path):
    return subprocess.check_output(["git", "show", f"HEAD:{path}"], text=True)


version = sys.argv[1]
manifest = Path("Cargo.toml")
lock = Path("Cargo.lock")
source = original(manifest)
locked = original(lock)
match = re.search(r'^name = "anitrack"\nversion = ".*"$', source, re.M)
new = f'name = "anitrack"\nversion = "{version}"'
if not match or match[0] == new:
    sys.exit("Expected a different AniTrack package version.")
updated = source.replace(match[0], new, 1)
# Accept a previous preparation only if it changed exactly these versions.
current = manifest.read_text(), lock.read_text()
if current == (source, locked):
    manifest.write_text(updated)
elif current != (updated, locked.replace(match[0], new, 1)):
    sys.exit("Commit or stash unrelated Cargo changes first.")
PY

# Let Cargo refresh the lockfile before applying the release workflow's check.
cargo check
actual=$(cargo pkgid --locked | sed 's/.*[#@]//')
[[ $actual == "$version" ]] || {
    echo "Cargo reported $actual, expected $version." >&2
    exit 1
}
cargo test --locked
git diff -- Cargo.toml Cargo.lock
git commit -m "$message" -- Cargo.toml Cargo.lock
if ! git tag -s "$tag" -m "$message"; then
    echo "Release committed. After resolving the error, retry on this commit:" >&2
    echo "git tag -s $tag -m '$message'" >&2
    exit 1
fi
echo "Created $tag locally. Push the branch, then push refs/tags/$tag after verification."

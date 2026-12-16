#!/usr/bin/env bash
# Ubuntu x86_64 runner. Check the full Cargo graph, including non-host targets.
set -euo pipefail
tool=cargo-deny-0.22.3-x86_64-unknown-linux-musl
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
curl -fsSL --retry 3 "https://github.com/EmbarkStudios/cargo-deny/releases/download/0.22.3/$tool.tar.gz" -o "$dir/tool.tar.gz"
echo "f035cdae94653ba549241b4ef9e442b35649e9f7f5c1ee462381571763a9ff8c  $dir/tool.tar.gz" | sha256sum -c
tar -xzf "$dir/tool.tar.gz" -C "$dir" "$tool/cargo-deny"
PATH="$dir/$tool:$PATH" cargo deny --locked check licenses
cmp node_modules/tailwindcss/LICENSE packaging/tailwind-LICENSE

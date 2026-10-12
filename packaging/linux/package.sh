#!/usr/bin/env bash
# Builds the Linux x86_64 release binary and packs it with the README and
# licence into dist/procreate-toolbox-<version>-linux-x86_64.tar.gz.
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"

version="${VERSION:-$(awk -F'"' '/^\[workspace.package\]/{p=1} p && /^version/{print $2; exit}' Cargo.toml)}"
target=x86_64-unknown-linux-gnu
bin="procreate-toolbox"
name="$bin-$version-linux-x86_64"
target_dir="${CARGO_TARGET_DIR:-$root/target}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

cargo build --release --locked -p procreate-toolbox --target "$target"

mkdir -p "$work/$name" dist
cp "$target_dir/$target/release/$bin" "$work/$name/"
cp README.md LICENSE ATTRIBUTION.md "$work/$name/"
tar -C "$work" -czf "dist/$name.tar.gz" "$name"
echo "Wrote dist/$name.tar.gz"

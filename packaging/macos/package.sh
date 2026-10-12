#!/usr/bin/env bash
# Builds a universal (arm64 and x86_64) Procreate Toolbox.app and wraps it in a
# .dmg. The app is ad-hoc signed only, so first launch needs right-click > Open.
#
#   packaging/macos/package.sh            # writes dist/procreate-toolbox-<version>-macos-universal.dmg
#   VERSION=1.2.3 packaging/macos/package.sh
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"

version="${VERSION:-$(awk -F'"' '/^\[workspace.package\]/{p=1} p && /^version/{print $2; exit}' Cargo.toml)}"
short_version="${version%%-*}"
app_name="Procreate Toolbox"
bin="procreate-toolbox"
dist="$root/dist"
target_dir="${CARGO_TARGET_DIR:-$root/target}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

export MACOSX_DEPLOYMENT_TARGET=11.0
targets=(aarch64-apple-darwin x86_64-apple-darwin)
cargo build --release --locked -p procreate-toolbox "${targets[@]/#/--target=}"

mkdir -p "$dist"
lipo -create -output "$work/$bin" "$target_dir/aarch64-apple-darwin/release/$bin" "$target_dir/x86_64-apple-darwin/release/$bin"
echo "Architectures: $(lipo -archs "$work/$bin")"

app="$work/stage/$app_name.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$work/$bin" "$app/Contents/MacOS/$bin"
cp assets/app-icon/icon.icns "$app/Contents/Resources/icon.icns"
sed -e "s/@SHORT_VERSION@/$short_version/g" packaging/macos/Info.plist.in > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist" >/dev/null
printf 'APPL????' > "$app/Contents/PkgInfo"
codesign --force --sign - --timestamp=none "$app/Contents/MacOS/$bin"
codesign --force --sign - --timestamp=none "$app"
codesign --verify --strict --verbose=1 "$app"

ln -s /Applications "$work/stage/Applications"
dmg="$dist/$bin-$version-macos-universal.dmg"
rm -f "$dmg"
# makehybrid avoids attaching a device, which is unreliable on CI runners.
hdiutil makehybrid -hfs -hfs-volume-name "$app_name" -hfs-openfolder "$work/stage" -o "$work/raw.dmg" "$work/stage" >/dev/null
hdiutil convert "$work/raw.dmg" -format UDZO -imagekey zlib-level=9 -o "$dmg" >/dev/null
echo "Wrote $dmg"

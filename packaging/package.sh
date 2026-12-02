#!/usr/bin/env bash
# Packs a built run-pooltool with assets/ for Linux or macOS.
# Usage: packaging/package.sh <linux|macos> <version> <binary> <out-dir>
# Output: <out-dir>/pooltool_RUST-<version>-<os>.tar.gz
# (macOS: the archive holds pooltool_RUST.app, assets inside Contents/Resources.)
set -euo pipefail
os="$1"; version="$2"; bin="$3"; out="$4"
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"
name="pooltool_RUST-${version}-${os}"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
mkdir -p "$out"
out="$(cd "$out" && pwd)"

case "$os" in
  linux)
    top="$stage/$name"
    mkdir -p "$top"
    install -m 755 "$bin" "$top/run-pooltool"
    cp -R "$root/assets" "$top/assets"
    ;;
  macos)
    top="$stage/$name"
    app="$top/pooltool_RUST.app"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    install -m 755 "$bin" "$app/Contents/MacOS/run-pooltool"
    cp -R "$root/assets" "$app/Contents/Resources/assets"
    sed "s/@VERSION@/${version}/g" "$here/Info.plist.in" > "$app/Contents/Info.plist"
    # Ad-hoc signature only: arm64 code must carry some signature to run.
    # It is not a developer signature (CONTRACT.md 13 Q5); failure is harmless.
    if command -v codesign >/dev/null 2>&1; then
      codesign --force --deep --sign - "$app" || echo "codesign (ad hoc) failed, continuing"
    fi
    ;;
  *) echo "unknown os: $os" >&2; exit 2 ;;
esac
cp "$root/LICENSE" "$root/NOTICE" "$root/README.md" "$here/FIRST_START.txt" "$top/"
tar -C "$stage" -czf "$out/$name.tar.gz" "$name"
echo "$out/$name.tar.gz"

#!/usr/bin/env bash
# Build a native Arch Linux package for VoiceFlow.
#
#   ./packaging/arch/build.sh cpu
#   ./packaging/arch/build.sh cuda
#
# The CPU and CUDA binaries are produced by the Tauri build first:
#   npm run tauri build -- --bundles deb
#   npm run tauri build -- --features cuda --bundles deb
#
# VOICEFLOW_BINARY can point at a saved copy of the binary when the target
# directory has already been overwritten by another variant.
set -euo pipefail

variant="${1:-cpu}"
case "$variant" in
  cpu)
    pkgbuild="PKGBUILD.cpu"
    pkgname="voiceflow"
    ;;
  cuda)
    pkgbuild="PKGBUILD.cuda"
    pkgname="voiceflow-cuda"
    ;;
  *)
    echo "usage: $0 [cpu|cuda]" >&2
    exit 2
    ;;
esac

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$script_dir/../.." && pwd)"
binary="${VOICEFLOW_BINARY:-$root/src-tauri/target/release/voiceflow-tauri}"

version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/src-tauri/Cargo.toml" | head -1)"
out_dir="$root/release/arch-$variant"
work_dir="$out_dir/work"
tarball="voiceflow-$version-x86_64.tar.gz"
stage_dir="$work_dir/voiceflow-$version-x86_64"

if [[ ! -x "$binary" ]]; then
  echo "error: binary not found or not executable: $binary" >&2
  echo "build it first with: npm run tauri build -- --bundles deb" >&2
  exit 1
fi

if [[ "$variant" == "cuda" ]] && ! ldd "$binary" | grep -q 'libcublas'; then
  echo "error: $binary does not link CUDA; build with --features cuda" >&2
  exit 1
fi

if [[ "$variant" == "cpu" ]] && ldd "$binary" | grep -q 'libcublas'; then
  echo "error: $binary links CUDA; build without --features cuda" >&2
  exit 1
fi

rm -rf "$work_dir"
mkdir -p "$stage_dir"

install -m755 "$binary" "$stage_dir/voiceflow-tauri"
install -m644 "$script_dir/voiceflow.desktop" "$stage_dir/voiceflow.desktop"
install -m644 "$root/src-tauri/icons/128x128.png" "$stage_dir/voiceflow-tauri.png"

tar -C "$stage_dir" -czf "$work_dir/$tarball" .
tarball_sha="$(sha256sum "$work_dir/$tarball" | cut -d' ' -f1)"
sed \
  -e "s/^pkgver=.*/pkgver=$version/" \
  -e "s/^sha256sums=.*/sha256sums=('$tarball_sha')/" \
  "$script_dir/$pkgbuild" > "$work_dir/PKGBUILD"

(
  cd "$work_dir"
  PKGDEST="$work_dir" makepkg --nodeps --noconfirm --cleanbuild --force
)

mkdir -p "$out_dir"
mv "$work_dir/$pkgname-$version-"*.pkg.tar.zst "$out_dir/"
rm -rf "$work_dir"
(
  cd "$out_dir"
  sha256sum -- "$pkgname-$version-"*.pkg.tar.zst > SHA256SUMS
)

echo
echo "Built:"
ls -lh "$out_dir/"*.pkg.tar.zst

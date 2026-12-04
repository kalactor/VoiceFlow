#!/usr/bin/env bash
# Build every Linux release artifact in release/:
#   release/linux-cpu/   Debian package, RPM, AppImage (non-Arch), bare binary
#   release/linux-cuda/  Debian package, RPM, AppImage (non-Arch), bare binary
#   release/arch-cpu/    native Arch package
#   release/arch-cuda/   native Arch package
#
# Requires: npm, Rust, CMake, makepkg (Arch), and nvcc for the CUDA build.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

bundles="deb,rpm,appimage"
if [[ -f /etc/arch-release ]]; then
  # linuxdeploy's GTK plugin assumes the Debian/Ubuntu gdk-pixbuf layout and
  # fails on current Arch. The CI workflow builds AppImages on Ubuntu 22.04.
  bundles="deb,rpm"
fi

version="$(sed -n 's/^version = "\(.*\)"/\1/p' src-tauri/Cargo.toml | head -1)"

copy_artifacts() {
  local variant="$1"
  local out="$root/release/linux-$variant"

  mkdir -p "$out"
  cp src-tauri/target/release/bundle/deb/VoiceFlow_"$version"_amd64.deb \
    "$out/VoiceFlow_${version}_amd64-$variant.deb"
  cp src-tauri/target/release/bundle/rpm/VoiceFlow-"$version"-1.x86_64.rpm \
    "$out/VoiceFlow-${version}-1.x86_64-$variant.rpm"
  if [[ -f src-tauri/target/release/bundle/appimage/VoiceFlow_"$version"_amd64.AppImage ]]; then
    cp src-tauri/target/release/bundle/appimage/VoiceFlow_"$version"_amd64.AppImage \
      "$out/VoiceFlow_${version}_amd64-$variant.AppImage"
  fi
  cp src-tauri/target/release/voiceflow-tauri "$out/voiceflow-tauri"
}

echo "==> CPU build"
npm run tauri build -- --bundles "$bundles"
copy_artifacts cpu
VOICEFLOW_BINARY="$root/release/linux-cpu/voiceflow-tauri" \
  ./packaging/arch/build.sh cpu

echo "==> CUDA build"
npm run tauri build -- --features cuda --bundles "$bundles"
copy_artifacts cuda
./packaging/arch/build.sh cuda

echo "==> Checksums"
for dir in "$root"/release/linux-cpu "$root"/release/linux-cuda \
  "$root"/release/arch-cpu "$root"/release/arch-cuda; do
  (
    cd "$dir"
    rm -f SHA256SUMS
    find . -maxdepth 1 -type f ! -name SHA256SUMS -printf '%P\0' | sort -z | xargs -0 sha256sum > SHA256SUMS
  )
done

echo
echo "Artifacts:"
find "$root/release" -maxdepth 2 -type f \
  \( -name '*.deb' -o -name '*.rpm' -o -name '*.pkg.tar.zst' -o -name '*.AppImage' \
     -o -name '*.exe' -o -name '*.msi' \) \
  -printf '  %p\n' | sort

# VoiceFlow 1.0.0 — release artifacts

All files are x86-64. Verify with `sha256sum -c SHA256SUMS` from this directory.

Tagged releases are built by `.github/workflows/release.yml`, which publishes
Debian, RPM, AppImage, Arch, NSIS, and MSI packages for both CPU and CUDA.
The files under the variant directories here were built locally on this
machine. The GitHub release also contains the CI-only Windows MSI/CUDA and
AppImage builds named below.

## Windows

| File | Variant |
|------|---------|
| `windows-cpu/VoiceFlow_1.0.0_x64-cpu-setup.exe` | CPU NSIS installer (local) |
| `windows-cpu/voiceflow-tauri.exe` | Portable CPU executable (local) |

The GitHub release adds `VoiceFlow_1.0.0_x64-cuda-setup.exe`,
`VoiceFlow_1.0.0_x64-cpu.msi`, `VoiceFlow_1.0.0_x64-cuda.msi`, and the
portable `voiceflow-tauri-windows-x64-cpu.exe` / `-cuda.exe`. They are built
on a native Windows runner because NVIDIA's toolkit cannot be cross-compiled
from Linux.

Requires the WebView2 Runtime and the Microsoft Visual C++ 2015–2022
Redistributable (x64). Installers are unsigned.

## Debian / Ubuntu

| File | Variant |
|------|---------|
| `linux-cpu/VoiceFlow_1.0.0_amd64-cpu.deb` | CPU (no CUDA) |
| `linux-cuda/VoiceFlow_1.0.0_amd64-cuda.deb` | NVIDIA CUDA |

```bash
sudo apt install ./linux-cpu/VoiceFlow_1.0.0_amd64-cpu.deb
```

## Fedora / RHEL

| File | Variant |
|------|---------|
| `linux-cpu/VoiceFlow-1.0.0-1.x86_64-cpu.rpm` | CPU (no CUDA) |
| `linux-cuda/VoiceFlow-1.0.0-1.x86_64-cuda.rpm` | NVIDIA CUDA |

```bash
sudo dnf install ./linux-cpu/VoiceFlow-1.0.0-1.x86_64-cpu.rpm
```

The CUDA packages need the NVIDIA driver and CUDA 13 runtime/cuBLAS installed
from NVIDIA.

## Arch Linux

| File | Variant |
|------|---------|
| `arch-cpu/voiceflow-1.0.0-1-x86_64.pkg.tar.zst` | CPU (no CUDA) |
| `arch-cuda/voiceflow-cuda-1.0.0-1-x86_64.pkg.tar.zst` | NVIDIA CUDA |

```bash
sudo pacman -U arch-cpu/voiceflow-1.0.0-1-x86_64.pkg.tar.zst
```

`voiceflow-cuda` depends on `cuda`; the two packages conflict, so install one.

## AppImage

The GitHub release contains `VoiceFlow_1.0.0_amd64-cpu.AppImage` and
`VoiceFlow_1.0.0_amd64-cuda.AppImage`, plus the portable Linux binaries
`voiceflow-tauri-linux-x86_64-cpu` and `-cuda`. The local AppImage build is
skipped because linuxdeploy's GTK plugin does not support this Arch host's
gdk-pixbuf layout; the workflow builds them on Ubuntu 22.04.

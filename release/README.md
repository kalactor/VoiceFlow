# VoiceFlow 1.0.0 — release artifacts

All files are x86-64. Verify with `sha256sum -c SHA256SUMS`.

Tagged releases are built by `.github/workflows/release.yml`, which publishes
the assets below for both CPU and NVIDIA CUDA. After installation the app and
its CLI are available as `voiceflow`.

## Windows

| File | Variant |
|------|---------|
| `VoiceFlow_1.0.0_x64-cpu-setup.exe` | CPU NSIS installer |
| `VoiceFlow_1.0.0_x64-cuda-setup.exe` | NVIDIA CUDA NSIS installer |
| `VoiceFlow_1.0.0_x64-cpu.msi` | CPU MSI installer |
| `VoiceFlow_1.0.0_x64-cuda.msi` | NVIDIA CUDA MSI installer |
| `voiceflow-windows-x64-cpu.exe` | Portable CPU executable |
| `voiceflow-windows-x64-cuda.exe` | Portable NVIDIA CUDA executable |

The CUDA installers are built on a native Windows runner because NVIDIA's
toolkit cannot be cross-compiled from Linux. Requires the WebView2 Runtime
and the Microsoft Visual C++ 2015–2022 Redistributable (x64). Installers are
unsigned.

## Debian / Ubuntu

| File | Variant |
|------|---------|
| `VoiceFlow_1.0.0_amd64-cpu.deb` | CPU (no CUDA) |
| `VoiceFlow_1.0.0_amd64-cuda.deb` | NVIDIA CUDA |

```bash
sudo apt install ./VoiceFlow_1.0.0_amd64-cpu.deb
```

## Fedora / RHEL

| File | Variant |
|------|---------|
| `VoiceFlow-1.0.0-1.x86_64-cpu.rpm` | CPU (no CUDA) |
| `VoiceFlow-1.0.0-1.x86_64-cuda.rpm` | NVIDIA CUDA |

```bash
sudo dnf install ./VoiceFlow-1.0.0-1.x86_64-cpu.rpm
```

## Arch Linux

| File | Variant |
|------|---------|
| `voiceflow-1.0.0-1-x86_64.pkg.tar.zst` | CPU (no CUDA) |
| `voiceflow-cuda-1.0.0-1-x86_64.pkg.tar.zst` | NVIDIA CUDA |

```bash
sudo pacman -U voiceflow-1.0.0-1-x86_64.pkg.tar.zst
```

`voiceflow-cuda` depends on `cuda`; the two packages conflict, so install one.

## AppImage and portable Linux

| File | Variant |
|------|---------|
| `VoiceFlow_1.0.0_amd64-cpu.AppImage` | CPU (no CUDA) |
| `VoiceFlow_1.0.0_amd64-cuda.AppImage` | NVIDIA CUDA |
| `voiceflow-linux-x86_64-cpu` | Portable CPU binary |
| `voiceflow-linux-x86_64-cuda` | Portable NVIDIA CUDA binary |

The CUDA packages need the NVIDIA driver and CUDA 13 runtime/cuBLAS installed
from NVIDIA. The CPU builds run on systems without CUDA.

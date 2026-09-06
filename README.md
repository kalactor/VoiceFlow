# VoiceFlow

A fast, lightweight desktop voice dictation utility built with **Tauri v2**, **React**, and **Rust**. Record with a global shortcut, transcribe locally via Whisper, and auto-paste into any application — all without sending audio to the cloud.

## Features

- **Hold-to-record global shortcut** — configurable hotkey (default: `Ctrl+Shift+F12` on Windows/Linux, `Cmd+Shift+F12` on macOS)
- **GPU-accelerated transcription** — CUDA support for NVIDIA GPUs (5–20× faster than CPU)
- **Quantized models** — downloads optimized Q5\_1 GGML models by default (~2× faster CPU inference, ~40% smaller)
- **Flash attention** — reduced memory bandwidth usage on both CPU and GPU
- **Multi-threaded inference** — automatically uses all available CPU cores
- **Model management UI** — download, monitor, and switch between Whisper models (tiny / base / small)
- **Auto-paste** — optionally injects transcript into the active window via clipboard
- **System tray app** — runs silently in background, settings accessible from tray
- **Recording overlay** — small always-on-top indicator while recording
- **Structured logging** — file-rotated logs with panic capture for diagnosability
- **Settings versioning** — schema migrations ensure forward compatibility
- **Configurable max recording length** — 5 s to 30 min
- **Cross-platform ready** — platform-aware hotkeys and paste keys (macOS Cmd, Windows/Linux Ctrl)

## Tech Stack

### Frontend

- React 18 + TypeScript
- Vite
- Tailwind CSS
- Framer Motion
- Lucide React icons
- Tauri JavaScript API

### Backend (Rust)

- **Tauri 2** — app framework
- **whisper-rs** — Whisper.cpp bindings (OpenMP + optional CUDA/Metal)
- **cpal** — cross-platform audio capture
- **ringbuf** — lock-free SPSC ring buffer for audio pipeline
- **rubato** — anti-aliased sinc resampling (48 kHz → 16 kHz)
- **tracing** + **tracing-subscriber** + **tracing-appender** — structured logging with daily file rotation
- **arboard** + **enigo** — clipboard access and keystroke injection
- **ureq** — model downloads with progress events
- **tauri-plugin-global-shortcut** — OS-level hotkey registration
- **tauri-plugin-single-instance** — prevent duplicate processes

## Project Structure

```text
voiceflow-tauri/
├── src/                          # React frontend
│   ├── App.tsx                   # Window router (main / overlay)
│   ├── main.tsx                  # Entry point
│   ├── styles.css                # Tailwind base
│   ├── components/
│   │   ├── Overlay.tsx           # Recording indicator overlay
│   │   ├── SettingsPage.tsx      # Settings UI + model management
│   │   └── Waveform.tsx          # Animated waveform visualizer
│   └── hooks/
│       └── useRecording.ts       # Backend event listener hook
├── src-tauri/                    # Rust backend
│   ├── src/
│   │   ├── lib.rs                # App setup, commands, recording orchestration
│   │   ├── main.rs               # Entry point
│   │   ├── audio.rs              # Audio capture, resampling, transcription
│   │   ├── models.rs             # Model discovery, download, quantized support
│   │   ├── injector.rs           # Clipboard paste injection
│   │   ├── logging.rs            # Tracing init, file rotation, panic hook
│   │   └── tray.rs               # System tray setup
│   ├── Cargo.toml
│   ├── clippy.toml
│   └── tauri.conf.json
├── package.json
├── tsconfig.json
├── vite.config.ts
├── tailwind.config.js
├── eslint.config.js
├── .prettierrc.json
└── .prettierignore
```

## How It Works

1. App starts as a tray-based Tauri application, registers the global shortcut.
2. **Press & hold** the shortcut → audio recording begins via CPAL (lock-free ring buffer).
3. **Release** the shortcut → recording stops, audio is drained from the ring buffer.
4. Audio is resampled to 16 kHz (anti-aliased sinc interpolation) if needed.
5. Whisper model is loaded (cached between runs) with GPU + flash attention enabled.
6. Transcription runs using all CPU cores (or GPU if CUDA build).
7. Result is emitted to the frontend and optionally pasted into the active window.

## Installation

### From Installer

Download the latest release:
- **Windows**: `VoiceFlow_x.x.x_x64-setup.exe` (NSIS) or `.msi`

### From Source

See [Development Setup](#development-setup) below.

## Settings

Accessible from the system tray icon. Configurable options:

| Setting | Description | Default |
|---------|-------------|---------|
| Model size | tiny / base / small | `base` |
| Language | Transcription language or auto-detect | `en` |
| Auto-paste | Inject result into active window | Enabled |
| Hotkey | Global recording shortcut | `Ctrl+Shift+F12` |
| Max recording | Maximum recording duration | 120 s |

Settings persist to `settings.json` in the OS app data directory with versioned schema migration.

## Model Downloads

Models are downloaded from [huggingface.co/ggerganov/whisper.cpp](https://huggingface.co/ggerganov/whisper.cpp):

| Model | Filename | Size | Speed |
|-------|----------|------|-------|
| tiny | `ggml-tiny-q5_1.bin` | ~31 MB | Fastest |
| base | `ggml-base-q5_1.bin` | ~57 MB | Balanced |
| small | `ggml-small-q5_1.bin` | ~181 MB | Most accurate |

Legacy FP16 models (`ggml-base.bin`, etc.) are also detected if already downloaded. The app prefers quantized models when both exist.

A download confirmation dialog appears for models larger than 50 MB.

## Development Setup

### Prerequisites

- **Node.js** 18+
- **Rust** 1.75+
- **Visual Studio 2022/2026** with C++ workload
- Tauri v2 prerequisites ([docs.tauri.app](https://docs.tauri.app/start/prerequisites/))

### Install dependencies

```powershell
npm install
```

### Run in development

```powershell
npx tauri dev
```

### Build (CPU-only)

```powershell
npx tauri build
```

### GPU support with CUDA (NVIDIA GPU acceleration)

Requires CUDA Toolkit 13+ and Ninja:

```powershell
# One-time: install Ninja, then close and reopen the terminal
winget install Ninja-build.Ninja
```

Set up the CUDA environment in each new terminal session
(adjust `v13.3` to your installed Toolkit version):

```powershell
$ninjaDir = Split-Path (Get-Command ninja).Source
$env:CMAKE_GENERATOR = "Ninja"
$env:CMAKE_MAKE_PROGRAM = "$ninjaDir\ninja.exe"
$env:CUDACXX = "C:\Program Files\NVIDIA GPU Computing Toolkit\CUDA\v13.3\bin\nvcc.exe"
$env:PATH = "C:\Program Files\NVIDIA GPU Computing Toolkit\CUDA\v13.3\bin;$ninjaDir;$env:PATH"
$env:NVCC_PREPEND_FLAGS = "-Xcompiler=/Zc:preprocessor"
```

Then run in development with GPU enabled:

```powershell
npx tauri dev --features cuda
```

Or build the release installer with GPU enabled:

```powershell
npx tauri build --features cuda
```

First CUDA build takes ~15 minutes (kernel compilation). Subsequent builds are cached.
Verify GPU offload via `nvidia-smi` (GPU-Util spikes during transcription)
and the `whisper: inference took Xms` line in the log file.

#### Reference benchmark (GTX 1660 6 GB, 6-core CPU, Q5_1 models)

Median inference time over repeated runs of the same clip
(1 warmup + 10 iters for the 21 s clip, 1 + 5 for the 77 s clip):

| Audio | Model | CPU | GPU | Speedup |
|-------|-------|-----|-----|---------|
| 21 s speech | tiny | 0.85 s | 0.28 s | 3.1× |
| 21 s speech | base | 1.8 s | 0.39 s | 4.6× |
| 21 s speech | small | 5.6 s | 0.78 s | 7.2× |
| 77 s speech | tiny | 2.7 s | 0.64 s | 4.2× |
| 77 s speech | base | 5.1 s | 0.79 s | 6.4× |
| 77 s speech | small | 17 s | 2.2 s | 7.9× |

Rule of thumb: a ~20 s dictation transcribes in under half a second on GPU
(~2 s on CPU with the default base model); a ~77 s recording takes under
a second on GPU (~5 s on CPU). Reproduce with
`powershell -ExecutionPolicy Bypass -File .\bench-all.ps1 -Wav <clip.wav>`.

## Code Quality

```powershell
# TypeScript
npm run typecheck        # tsc --noEmit
npm run lint             # ESLint
npm run format:check     # Prettier

# Rust (from src-tauri/)
cargo check
cargo clippy
```

## Tauri Commands (Backend API)

| Command | Description |
|---------|-------------|
| `get_settings` | Load persisted settings |
| `set_settings` | Save settings with validation |
| `check_model` | Check if a model file exists |
| `get_model_status` | Get download/availability status |
| `download_model` | Download a model with progress events |
| `stop_recording` | Signal recording to stop |
| `preload_model` | Load model into memory (cache) |

## Logging

Structured logs are written to:

| OS | Path |
|----|------|
| Windows | `%APPDATA%\com.voiceflow.app\logs\` |
| macOS | `~/Library/Application Support/com.voiceflow.app/logs/` |
| Linux | `~/.local/share/com.voiceflow.app/logs/` |

Logs rotate daily. Panics are captured and written to the log file.

Performance timing is logged for each transcription:
```
whisper: using 12 threads
whisper: resample took 45ms for 5.2s of audio
whisper: inference took 1200ms
```

## Troubleshooting

### Transcription is slow

- Ensure you're using **quantized models** (Q5\_1) — re-download from Settings if using legacy FP16.
- Build with `--features cuda` if you have an NVIDIA GPU.
- Check logs for thread count — should match your CPU core count.

### Settings does not reopen from tray

The Settings window hides on close instead of being destroyed. Reopen from the system tray menu.

### Model is not detected

Model status refreshes automatically. Ensure the file is in the app data models directory. Both quantized (`ggml-base-q5_1.bin`) and FP16 (`ggml-base.bin`) filenames are searched.

### Download progress looks stuck

Some servers may not provide `content-length`. VoiceFlow uses expected model sizes as a fallback for progress estimation.

### Shortcut does not save

Use a valid shortcut format:
```text
Ctrl+Shift+F12
Ctrl+Alt+R
Alt+Space
```

If a shortcut is already claimed by another application, an error is shown in Settings.

## Architecture Notes

- **Lock-free audio pipeline** — SPSC ring buffer between CPAL callback thread and drainer thread prevents mutex contention
- **Anti-aliased resampling** — 64-tap sinc interpolation (rubato) with linear fallback
- **Model caching** — WhisperContext is kept in memory between transcriptions, only reloaded on model change
- **Graceful shutdown** — all resources released cleanly on quit
- **Settings migration** — versioned schema with automatic migration on load

## License

Private — not yet open source.

## Privacy

- All transcription is performed **locally** on your machine.
- No audio or text is sent to any external server.
- Model downloads require internet access (Hugging Face).

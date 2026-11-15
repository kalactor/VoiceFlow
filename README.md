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
│   │   ├── Overlay.tsx           # Recording indicator overlay (pill)
│   │   ├── SettingsPage.tsx      # Settings UI + model management
│   │   ├── DictionaryPanel.tsx   # Dictionary editor (phrase replacements)
│   │   ├── HistoryPanel.tsx      # Transcription history + stats
│   │   ├── FirstLaunchSplash.tsx # First-run onboarding overlay
│   │   ├── TranscriptToast.tsx   # Transcript result toast
│   │   ├── CustomSelect.tsx      # Accessible dropdown (flip/scroll/truncate)
│   │   ├── WindowChrome.tsx      # Custom titlebar (frameless window)
│   │   └── macos.tsx             # macOS-style UI helpers
│   └── hooks/
│       └── useRecording.ts       # Backend event listener hook
├── src-tauri/                    # Rust backend
│   ├── src/
│   │   ├── lib.rs                # App setup, commands, recording orchestration
│   │   ├── main.rs               # Entry point
│   │   ├── audio.rs              # Audio capture, resampling, transcription
│   │   ├── models.rs             # Model discovery, download, quantized support
│   │   ├── injector.rs           # Clipboard + paste-backend chain (Wayland/X11)
│   │   ├── platform.rs           # Session/compositor detection (X11/Wayland)
│   │   ├── portal.rs             # Wayland GlobalShortcuts portal (Linux only)
│   │   ├── mics.rs               # Microphone list curation
│   │   ├── history.rs            # Transcription history store + export
│   │   ├── dictionary.rs         # Phrase-replacement dictionary
│   │   ├── logging.rs            # Tracing init, file rotation, panic hook
│   │   └── tray.rs               # System tray / top-bar indicator
│   ├── capabilities/             # Tauri v2 permission sets
│   ├── examples/bench.rs         # CPU/GPU transcription benchmark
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

- **Linux**: no packaged installer yet — run from source
  (see [Linux / Wayland (Hyprland)](#linux--wayland-hyprland)).

## Linux / Wayland (Hyprland)

> Status: native Wayland support is implemented (see `WAYLAND.md`).
> Auto-paste uses the `wtype` → `dotool` → `ydotool` chain (Settings →
> General → Output → Paste method); the global hotkey binds through the
> `org.freedesktop.portal.GlobalShortcuts` portal on Hyprland/KDE (and
> recent GNOME), with compositor-native binds (`--toggle-record`) and an
> XWayland plugin fallback for compositors without portal support
> (Sway/river). Mic capture, Whisper, settings, history, and dictionary
> work unchanged on Linux.

### Required packages (Arch)

```bash
# Build tools (cmake is required — whisper.cpp compiles from source;
# without it the build fails with "is `cmake` not installed?";
# clang/libclang is required by whisper-rs's bindgen step)
sudo pacman -S --needed base-devel cmake clang nodejs npm rust

# Tauri v2 Linux prerequisites (notably webkit2gtk-4.1) —
# full list at https://docs.tauri.app/start/prerequisites/

# Runtime: clipboard, Wayland paste backend, portals
sudo pacman -S --needed wl-clipboard wtype \
  xdg-desktop-portal xdg-desktop-portal-hyprland

# Optional: Noctalia already hosts the tray widget out of the box;
# install `waybar` only if you want the Waybar tray instead.
# Optional alternate paste backend (AUR): `dotool`
```

### Required packages (Ubuntu / Debian)

```bash
# Build tools (cmake required — whisper.cpp compiles from source;
# clang/libclang required by whisper-rs's bindgen step)
sudo apt install build-essential cmake clang libclang-dev curl file libssl-dev pkg-config

# Tauri v2 Linux prerequisites (WebKitGTK 4.1 + friends)
sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev \
  libayatana-appindicator3-dev librsvg2-dev

# Node.js 18+ and Rust: install via nodesource + rustup if not present.

# Runtime: clipboard + Wayland paste backends + portal
sudo apt install wl-clipboard wtype xdg-desktop-portal
# GNOME: also `xdg-desktop-portal-gnome`; KDE: `xdg-desktop-portal-kde`.
# GNOME tray needs: `gnome-shell-extension-appindicator` (then enable it).
# `wtype` only works on wlroots compositors; on GNOME/KDE Wayland install
# `ydotool` (needs the `ydotoold` daemon) or `dotool` (needs `input` group).
```

Desktop environments: KDE Plasma and GNOME are supported on both X11 and
Wayland. On X11 (any DE, including Xfce/Cinnamon) the classic hotkey +
paste path is used automatically; on Wayland the portal hotkey + paste
chain kicks in based on the detected compositor.

### Portal health check

```bash
echo "$XDG_SESSION_TYPE $XDG_CURRENT_DESKTOP $WAYLAND_DISPLAY"
# expect: wayland Hyprland wayland-1

systemctl --user status xdg-desktop-portal xdg-desktop-portal-hyprland
busctl --user list | grep -i portal
# expect: org.freedesktop.portal.Desktop owned, plus
# org.freedesktop.impl.portal.desktop.hyprland listed
```

If `xdg-desktop-portal-hyprland` failed with
`[CRITICAL] Couldn't connect to a wayland compositor`, the systemd user
environment is missing the Wayland sockets — re-import and restart:

```bash
systemctl --user import-environment WAYLAND_DISPLAY HYPRLAND_INSTANCE_SIGNATURE
systemctl --user reset-failed xdg-desktop-portal-hyprland
systemctl --user restart xdg-desktop-portal-hyprland
```

(A green portal state is not strictly needed for the XWayland fallback,
but Phase 2's GlobalShortcuts portal will require it.)

### Running on Hyprland

```bash
npx tauri dev
```

> Note: on NVIDIA proprietary drivers the app sets
> `WEBKIT_DISABLE_DMABUF_RENDERER=1` itself at startup (WebKitGTK's dmabuf
> renderer otherwise kills the Wayland client with `Error 71` the first
> time a window maps). Export it manually only to override that default.

The global hotkey binds automatically through the desktop portal
(`org.freedesktop.portal.GlobalShortcuts`) — no XWayland needed for it.
The portal only *registers* the shortcut; the key itself is assigned
compositor-side:

```ini
# hyprland.conf — bind any key to the registered VoiceFlow shortcut:
bind = CTRL SHIFT, F12, global, com.voiceflow.app:voiceflow-record
```

For Hyprland 0.57+ with the Lua config (`binds.lua`), the equivalent is:

```lua
hl.bind("CTRL + SHIFT + F12", hl.dsp.global("com.voiceflow.app:voiceflow-record"))
```

(`hyprctl globalshortcuts` lists the registration. On KDE/recent GNOME
the Settings hotkey is offered as the default trigger instead.)
On first bind the compositor may show a consent dialog; the assigned
trigger is logged (`portal: bound …`). Changing the hotkey in Settings
rebinds it live. If the portal cannot bind (e.g. Sway/river), the app
falls back to the X11 plugin path — run with `GDK_BACKEND=x11` in that
case so hotkey + auto-paste keep working:

```bash
# Interim XWayland fallback (also the pre-Phase-2 behavior).
GDK_BACKEND=x11 npx tauri dev
```

> Note: from-source runs need an app id the portal can resolve. The app
> writes a `NoDisplay` `com.voiceflow.app.desktop` entry (pointing at the
> running binary, never overwritten) on first Wayland launch; packaged
> installs ship their own.

### Compositor-native binds (alternative, any compositor)

Instead of (or alongside) the portal, bind keys in the compositor to
drive the running tray app — works on Sway/River too:

```ini
# hyprland.conf — toggle mode (press to start, press again to stop):
bind = SUPER, V, exec, voiceflow-tauri --toggle-record

# Hold mode without portal (press … release):
bind  = SUPER, V, exec, voiceflow-tauri --start-recording
bindr = SUPER, V, exec, voiceflow-tauri --stop-recording
```

Available flags: `--toggle-record`, `--start-recording`,
`--stop-recording`. The tray app must already be running (a cold start
carrying a flag boots normally).

### Hyprland window rules (recording overlay)

The overlay (title `VoiceFlow Overlay`, class `voiceflow-tauri`, 200×44
pill) cannot pin itself on Wayland (`always_on_top` / `set_position` are
no-ops) — pin it from the compositor side so it floats above the focused
window while recording.

> **This rule is required for auto-paste to work.** `nofocus` is the
> important part: without it Hyprland gives the overlay keyboard focus
> when it maps, so the `wtype`/`ydotool` Ctrl+V lands in the overlay
> instead of the app you were typing into. The rule also stops the pill
> from being draggable/clickable and removes the border + shadow that
> otherwise draw a box around the pill.

Match on the **title** (`VoiceFlow Overlay`) — the overlay and the main
Settings window share the class `voiceflow-tauri`, so a class-only rule
would wrongly float/unfocus Settings too. The title is unique to the pill.

#### Lua config (Hyprland 0.55+)

Since Hyprland 0.55 the config is Lua (`hyprland.lua`, `hl.*` API). Each
`hl.window_rule` takes a `match` table plus the effects to apply. `no_focus`
is the one that fixes auto-paste; `border_size = 0` removes the box:

```lua
-- hyprland.lua
for _, effect in ipairs({
    { float      = true },
    { pin        = true },
    { no_focus   = true },  -- keeps focus on your app so paste lands there
    { no_blur    = true },
    { border_size = 0 },    -- replaces the old `noborder`
    { no_shadow  = true },
    { no_anim    = true },
    { opacity    = "1.0 override 1.0 override" },
    { rounding   = 22 },    -- half the pill height: clip the window to a capsule
}) do
    local rule = { match = { title = "^(VoiceFlow Overlay)$" } }
    for k, v in pairs(effect) do rule[k] = v end
    hl.window_rule(rule)
end
```

Or spelled out one rule per effect (equivalent, more explicit):

```lua
hl.window_rule({ match = { title = "^(VoiceFlow Overlay)$" }, float = true })
hl.window_rule({ match = { title = "^(VoiceFlow Overlay)$" }, pin = true })
hl.window_rule({ match = { title = "^(VoiceFlow Overlay)$" }, no_focus = true })
hl.window_rule({ match = { title = "^(VoiceFlow Overlay)$" }, no_blur = true })
hl.window_rule({ match = { title = "^(VoiceFlow Overlay)$" }, border_size = 0 })
hl.window_rule({ match = { title = "^(VoiceFlow Overlay)$" }, no_shadow = true })
hl.window_rule({ match = { title = "^(VoiceFlow Overlay)$" }, no_anim = true })
hl.window_rule({ match = { title = "^(VoiceFlow Overlay)$" }, opacity = "1.0 override 1.0 override" })
-- 22 = half the overlay height: clips the square window surface into a pill.
hl.window_rule({ match = { title = "^(VoiceFlow Overlay)$" }, rounding = 22 })
```

`opacity = "1.0 override 1.0 override"` matters because the overlay never
takes focus: the global `inactive_opacity` would otherwise permanently dim
it. The `override` keywords are required — without them the global
decoration opacity still applies on top of the rule. `rounding` clips the
200×44 window into the capsule shape; on Linux the overlay paints an
opaque surface that fills the whole window (WebKitGTK can drop the window
background on partial repaints if the surface uses alpha), so compositor
rounding is what keeps the corners clean.

#### hyprlang config (Hyprland ≤ 0.54)

If you still use the classic `hyprland.conf`:

```ini
# Hyprland 0.52–0.54
windowrule = float,       title:^(VoiceFlow Overlay)$
windowrule = pin,         title:^(VoiceFlow Overlay)$
windowrule = no_focus on, title:^(VoiceFlow Overlay)$
windowrule = no_blur on,  title:^(VoiceFlow Overlay)$
windowrule = border_size 0, title:^(VoiceFlow Overlay)$
windowrule = rounding 22, title:^(VoiceFlow Overlay)$
windowrule = opacity 1.0 override 1.0 override, title:^(VoiceFlow Overlay)$

# Older (≤ 0.52) single-line v2 alias:
# windowrulev2 = float, pin, nofocus, noborder, noshadow, rounding 22, opacity 1.0 override 1.0 override, title:^(VoiceFlow Overlay)$
```

After editing, reload with `hyprctl reload`. Verify the overlay's title
while recording with `hyprctl clients | grep -A2 -i voiceflow`.

### Tray icon

The tray is the recording indicator on Wayland (icon badge + `● MM:SS`
title + tooltip; see `WAYLAND.md` "Dynamic tray"). It needs a host:

The tray uses the standard StatusNotifierItem / AppIndicator protocol, so
any SNI-capable host shows it:

- **KDE Plasma**: works out of the box — the system tray hosts it natively
  (X11 and Wayland).
- **GNOME**: the built-in top bar drops legacy tray icons; install the
  [AppIndicator and KStatusNotifierItem Support](https://extensions.gnome.org/extension/615/appindicator-support/)
  extension (packaged as `gnome-shell-extension-appindicator` on
  Ubuntu/Debian, `gnome-shell-extension-appindicator` on Arch) and the icon
  appears.
- **Noctalia** (Hyprland): already enabled — the default bar includes the
  `tray` widget.
- **Waybar** (Hyprland/Sway/wlroots): add a `tray` module:

```jsonc
// ~/.config/waybar/config
"modules-right": [ /* … */ "tray" ],
"tray": { "icon-size": 18, "spacing": 8 }
```

Note (Tauri-documented): tray *click* events don't fire on Linux — use the
right-click menu (Settings / Stop recording / Quit), never left-click.
On Windows and macOS, left-click opens the menu as usual.

### Wayland limitations (until Phases 1–3)

- **Global hotkey** binds via the portal on Hyprland/KDE (recent GNOME);
  Sway/river fall back to the plugin under `GDK_BACKEND=x11`, or use
  compositor binds with `--toggle-record` (Phase 2, see above).
- **Auto-paste** works natively via `wtype` → `dotool` → `ydotool`
  (needs `wtype` installed; `dotool` needs the `input` group, `ydotool`
  needs the `ydotoold` daemon). If every backend fails, the transcript
  stays on the clipboard and the overlay tells you to paste manually.
  The XWayland fallback below remains an alternative.
- **Overlay position** is compositor-controlled → the pin rules above are the
  fix; custom drag position is best-effort on Wayland.
- **ALSA `find_matching_chmap` warnings** at startup are harmless noise from
  audio device enumeration, not errors.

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
- **clang / libclang** (whisper-rs's bindgen build step)
- **Windows**: Visual Studio 2022/2026 with C++ workload
- **Linux (Arch/Hyprland)**: `base-devel`, `cmake`, `clang`, plus the Tauri v2
  Linux prerequisites — see [Linux / Wayland (Hyprland)](#linux--wayland-hyprland)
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

Works on Windows, Linux, and macOS with no GPU toolkit required (uses
multi-threaded OpenMP CPU inference):

```bash
npx tauri build
```

### GPU support with CUDA (NVIDIA GPU acceleration)

CUDA is opt-in via the `cuda` Cargo feature and works on both Windows and
Linux. Without the feature the app builds CPU-only (multi-threaded OpenMP)
and runs everywhere. The GPU path is a no-op at runtime on a CPU build, so a
single codebase covers both.

#### Windows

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

#### Linux (Ubuntu / Debian / Arch)

Install the NVIDIA CUDA Toolkit (provides `nvcc`) plus `cmake` and a
C/C++ compiler. whisper.cpp compiles from source, so these are required.

```bash
# Ubuntu / Debian
sudo apt install nvidia-cuda-toolkit cmake build-essential
# (Alternatively install the official CUDA repo from developer.nvidia.com
#  for the newest toolkit; the distro package lags but works.)

# Arch
sudo pacman -S --needed cuda cmake base-devel
```

Make sure `nvcc` is on `PATH` (the Arch `cuda` package installs it under
`/opt/cuda/bin`, which may need adding to your shell):

```bash
export PATH="/opt/cuda/bin:$PATH"   # Arch; skip on Ubuntu/Debian
nvcc --version                       # sanity check
```

Then build or run with the `cuda` feature:

```bash
# Development
npx tauri dev --features cuda

# Release build
npx tauri build --features cuda
```

If `nvcc` uses a newer host GCC than CUDA supports, point it at an older
compiler with `CUDAHOSTCXX` (e.g. `export CUDAHOSTCXX=g++-13`).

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

### Microphone list

The picker shows real capture devices with friendly names
(`Front microphone (Built-in audio)`); raw ALSA outputs, route aliases
and monitor taps are hidden. Bluetooth headsets are only reachable
through **Default microphone** — set the headset as the default source
in your system mixer (e.g. Noctalia volume panel) and keep VoiceFlow on
Default. If a previously saved device disappears, recording falls back
to the default input with a warning in the log.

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

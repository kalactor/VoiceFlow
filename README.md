# VoiceFlow

A fast, lightweight desktop voice dictation utility built with **Tauri v2**, **React**, and **Rust**. Record with a global shortcut, transcribe locally via Whisper, and auto-paste into any application — all without sending audio to the cloud.

**New here?** Jump to [Installation](#installation) and [Development setup](#development-setup).

## Contents

- [Features](#features)
- [How it works](#how-it-works)
- [Installation](#installation)
- [Linux / Wayland](#linux--wayland)
- [macOS](#macos)
- [Settings](#settings)
- [Model downloads](#model-downloads)
- [Development setup](#development-setup)
- [Code quality](#code-quality)
- [Troubleshooting](#troubleshooting)
- [Architecture notes](#architecture-notes)
- [License](#license) · [Privacy](#privacy)

## Features

- **Hold-to-record global shortcut** — configurable hotkey (default: `Ctrl+Shift+F12` on Windows/Linux, `Cmd+Shift+F12` on macOS)
- **Native Wayland support** — portal-based global shortcuts, `wtype`/`dotool`/`ydotool` paste chain, compositor-aware overlay and tray indicator
- **GPU-accelerated transcription** — CUDA on NVIDIA GPUs (5–20× faster than CPU) and optional Metal on Apple Silicon
- **Quantized models** — downloads optimized Q5\_1 GGML models by default (~2× faster CPU inference, ~40% smaller)
- **Flash attention** — reduced memory bandwidth usage on both CPU and GPU
- **Multi-threaded inference** — automatically uses all available CPU cores
- **Model management UI** — download, monitor, and switch between Whisper models, from tiny up to large-v3-turbo and Distil-Whisper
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
VoiceFlow/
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

### Supported platforms

| Platform | Status | Notes |
|----------|--------|-------|
| Windows 10/11 (x64) | Supported | NSIS installer / MSI; WebView2 runtime and VC++ 2015–2022 x64 redistributable |
| macOS 11+ (Intel / Apple Silicon) | Supported | `.app` bundle; Accessibility permission for auto-paste |
| Linux X11 | Supported | built-in hotkey + paste, no extra helpers |
| Linux Wayland — Hyprland / Sway / wlroots | Supported | portal hotkey, `wtype` paste, Hyprland window rule |
| Linux Wayland — KDE Plasma / GNOME | Supported | portal hotkey, `dotool`/`ydotool` paste |

### Quick start (from source)

The only prerequisite is the build toolchain — install it once for your OS
(see [Install the build toolchain](#1-install-the-build-toolchain)). The
first build compiles whisper.cpp, so expect a few minutes; later builds are
incremental.

```bash
git clone https://github.com/kalactor/VoiceFlow.git
cd VoiceFlow
npm install
npm run tauri dev
```

Then:

1. On first launch (no model installed yet) the Settings window opens and
   the `base` model downloads automatically. Afterwards, open Settings from
   the tray / menu-bar icon — the app starts hidden.
2. Pick your microphone in Settings; switch the model there if you prefer
   `tiny` or `small`.
3. Hold the recording shortcut (`Ctrl+Shift+F12`; `Cmd+Shift+F12` on macOS),
   speak, and release. The transcript is pasted into the focused app.

On Linux/Wayland, also install the runtime helpers and compositor window
rules — see [Linux / Wayland](#linux--wayland). On macOS, grant
Accessibility permission for auto-paste — see [macOS](#macos).

### Packaged builds

Tagged releases (`v*`) are built and published automatically by
[`release.yml`](.github/workflows/release.yml) on GitHub Actions. Every
release contains CPU and NVIDIA CUDA builds for all supported formats:

| OS | CPU | NVIDIA CUDA |
|----|-----|-------------|
| Windows 10/11 x64 | NSIS `.exe`, `.msi`, portable `.exe` | same, built on a Windows runner |
| Debian / Ubuntu x64 | `.deb`, AppImage | same |
| Fedora / RHEL x64 | `.rpm` (dependency-checked in a clean Fedora container) | same |
| Arch Linux x64 | binary `voiceflow-*.pkg.tar.zst` | binary `voiceflow-cuda-*.pkg.tar.zst` |

All packages install the executable as `voiceflow` (on Linux,
`/usr/bin/voiceflow`).

Local builds are collected under `release/` (ignored by git). Build the Linux
packages (Debian, RPM, Arch, checksums) in one pass:

```bash
npm run build:linux:release
```

The script builds CPU first, packages it, then rebuilds with the `cuda`
feature and packages the GPU variant. AppImages are built by CI on Ubuntu
22.04; the local script skips them on Arch because linuxdeploy's GTK plugin
does not support current Arch's gdk-pixbuf layout. CUDA builds require `nvcc`;
see [GPU support with CUDA](#gpu-support-with-cuda-nvidia-gpu-acceleration).

Build Windows installers on a Windows host:

```powershell
npm run build:windows:cpu
npm run build:windows:cuda
```

The Windows CUDA build must run on Windows because NVIDIA's toolkit does not
cross-compile to Windows from Linux. The
[`release.yml`](.github/workflows/release.yml) workflow builds both Windows
variants on GitHub Actions; push a `v*` tag to publish a release, or run the
workflow manually to build artifacts without publishing.

Install the packages with:

```bash
# Debian / Ubuntu
sudo apt install ./VoiceFlow_<version>_amd64-cpu.deb

# Fedora / RHEL
sudo dnf install ./VoiceFlow-<version>-1.x86_64-cpu.rpm

# Arch Linux
sudo pacman -U voiceflow-<version>-1-x86_64.pkg.tar.zst

# AppImage (no install)
chmod +x VoiceFlow_<version>_amd64-cpu.AppImage
./VoiceFlow_<version>_amd64-cpu.AppImage
```

Use the matching `-cuda` file for the GPU build. The Arch `voiceflow-cuda`
package depends on `cuda`. For the Windows, Debian, RPM, and AppImage CUDA
builds, install the NVIDIA driver and CUDA 13 runtime (cuBLAS) from NVIDIA
first; the CPU packages have no CUDA dependency. AppImages use FUSE; if FUSE
is unavailable, run the AppImage with `--appimage-extract-and-run`. Windows
installers are not code-signed, so SmartScreen may show a warning on first
launch. The Windows build uses the WebView2 Runtime (bootstrapped by the
installer) and the Microsoft Visual C++ 2015–2022 Redistributable (x64). Build
instructions and prerequisites are in
[Development setup](#development-setup).


## Linux / Wayland

> Status: native Wayland support is implemented (see `WAYLAND.md`).
> Auto-paste uses the `wtype` → `dotool` → `ydotool` chain (Settings →
> General → Output → Paste method); the global hotkey binds through the
> `org.freedesktop.portal.GlobalShortcuts` portal on Hyprland/KDE (and
> recent GNOME), with compositor-native binds (`--toggle-record`) and an
> XWayland plugin fallback for compositors without portal support
> (Sway/river). Mic capture, Whisper, settings, history, and dictionary
> work unchanged on Linux.

### Runtime packages (Arch)

These are needed to *use* VoiceFlow. For the compiler/CMake/WebKitGTK build
dependencies, see
[Development setup → Linux — Arch](#linux--arch).

```bash
# Wayland paste backend + portals
sudo pacman -S --needed wtype xdg-desktop-portal xdg-desktop-portal-hyprland

# Optional: wl-clipboard (test the clipboard from a terminal)
# Optional alternate paste backend (AUR): dotool
# Waybar is optional — Noctalia already hosts the tray widget.
```

### Runtime packages (Ubuntu / Debian)

```bash
sudo apt install wtype xdg-desktop-portal
# GNOME: also `xdg-desktop-portal-gnome`; KDE: `xdg-desktop-portal-kde`.
# Optional: `wl-clipboard` (test the clipboard from a terminal).
# GNOME tray needs: `gnome-shell-extension-appindicator` (then enable it).
# `wtype` only works on wlroots compositors; on GNOME/KDE Wayland install
# `ydotool` (needs the `ydotoold` daemon) or `dotool` (needs `input` group).
```

For the build toolchain see
[Development setup → Linux — Ubuntu / Debian](#linux--ubuntu--debian).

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

(A green portal state is only needed for the GlobalShortcuts portal; the
XWayland fallback below works without it.)

### Running on Hyprland

```bash
npm run tauri dev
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
# Interim XWayland fallback (hotkey + paste via the X11 path).
GDK_BACKEND=x11 npm run tauri dev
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
bind = SUPER, V, exec, voiceflow --toggle-record

# Hold mode without portal (press … release):
bind  = SUPER, V, exec, voiceflow --start-recording
bindr = SUPER, V, exec, voiceflow --stop-recording
```

Available flags: `--toggle-record`, `--start-recording`,
`--stop-recording`. The tray app must already be running (a cold start
carrying a flag boots normally).

### Hyprland window rules (recording overlay)

The overlay (title `VoiceFlow Overlay`, class `voiceflow`, 200×44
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
Settings window share the class `voiceflow`, so a class-only rule
would wrongly float/unfocus Settings too. The title is unique to the pill.

> **Upgrading from an older build?** The window class changed from
> `voiceflow-tauri` to `voiceflow` when the executable was renamed. A rule
> that still matches the old class silently stops applying, so Hyprland
> tiles the overlay as a normal window instead of a floating pill. Match on
> the title as shown below (recommended), or update the class to
> `^voiceflow$`.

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

### Wayland limitations

- **Global hotkey** binds via the portal on Hyprland/KDE (recent GNOME);
  Sway/river fall back to the plugin under `GDK_BACKEND=x11`, or use
  compositor binds with `--toggle-record` (see above).
- **Auto-paste** works natively via `wtype` → `dotool` → `ydotool`
  (needs `wtype` installed; `dotool` needs the `input` group, `ydotool`
  needs the `ydotoold` daemon). If every backend fails, the transcript
  stays on the clipboard and the overlay tells you to paste manually.
  The XWayland fallback below remains an alternative.
- **Overlay position** is compositor-controlled → the pin rules above are the
  fix; custom drag position is best-effort on Wayland.
- **ALSA `find_matching_chmap` warnings** at startup are harmless noise from
  audio device enumeration, not errors.

## macOS

Build from source with the [development setup](#development-setup), then:

- **Grant Accessibility permission for auto-paste.** The first time VoiceFlow
  sends `Cmd+V`, macOS may block synthetic keystrokes. Open
  **System Settings → Privacy & Security → Accessibility**, enable VoiceFlow,
  and restart the app. No Input Monitoring permission is needed for the
  hotkey itself (it is registered through the system global-shortcut API).
- **Hotkey** — default `Cmd+Shift+F12`; change it in Settings.
- **GPU inference (optional)** — builds are CPU-only by default. Apple
  Silicon users can enable Metal:
  ```bash
  npm run tauri dev -- --features metal
  npm run tauri build -- --features metal
  ```
- **Quit** — use the menu-bar icon's menu. Closing the Settings window only
  hides it, like the other platforms.

## Settings

Accessible from the system tray icon. Configurable options:

| Setting | Description | Default |
|---------|-------------|---------|
| Model size | tiny / base / small / English variants / large-v3-turbo / large-v3 / distil-large-v3.5 (download from Settings) | `base` |
| Language | Transcription language or auto-detect | `en` |
| Microphone | Capture device; Bluetooth headsets work via “Default microphone” | system default |
| Recording mode | Hold to talk, or press once to start and again to stop | Hold |
| Hotkey | Global recording shortcut | `Ctrl+Shift+F12` / `Cmd+Shift+F12` |
| Auto-paste | Inject the transcript into the focused window | Enabled |
| Paste method | `auto`, `wtype`, `dotool`, `ydotool`, or clipboard-only | `auto` |
| Max recording | Maximum recording duration | 120 s |
| Overlay | Which pill elements to show (dot, timer, waveform, mic, app icon) | timer + waveform |
| Auto-start | Launch VoiceFlow at login | Disabled |
| Theme | system / light / dark | system |

Settings persist to `settings.json` in the OS app data directory with versioned schema migration.

## Model Downloads

Models are downloaded on demand from Hugging Face:

| Model | Filename | Size | Notes |
|-------|----------|------|-------|
| tiny | `ggml-tiny-q5_1.bin` | 31 MB | Fastest, multilingual |
| base | `ggml-base-q5_1.bin` | 57 MB | Balanced default, multilingual |
| small | `ggml-small-q5_1.bin` | 181 MB | Higher accuracy, multilingual |
| base.en | `ggml-base.en-q5_1.bin` | 57 MB | English-only, better than base |
| small.en | `ggml-small.en-q5_1.bin` | 181 MB | English-only, best CPU accuracy |
| large-v3-turbo | `ggml-large-v3-turbo-q5_0.bin` | 547 MB | Near large-v3 accuracy, ~8× faster decoder |
| large-v3 | `ggml-large-v3-q5_0.bin` | 1.0 GB | Highest multilingual accuracy |
| distil-large-v3.5 | `ggml-model.bin` | 1.4 GB | English-only, large-model accuracy with a 2-layer decoder |

The large models fit in 6 GB of VRAM, but need a CUDA or Metal build to run
fast enough for dictation. On a CPU-only build, stay with `small`,
`small.en`, or smaller. Models marked English-only always transcribe as
English, regardless of the Language setting. `distil-large-v3.5` comes from
[distil-whisper/distil-large-v3.5-ggml](https://huggingface.co/distil-whisper/distil-large-v3.5-ggml);
the rest come from
[ggerganov/whisper.cpp](https://huggingface.co/ggerganov/whisper.cpp).

Legacy FP16 files (`ggml-base.bin`, etc.) are still detected for tiny, base,
and small if already downloaded. The app prefers the quantized file when both
exist.

A download confirmation dialog appears for models larger than 50 MB. Model
downloads are verified against known sizes/checksums and can be cancelled
from Settings.

Models live in the OS app-data directory:

| OS | Models directory |
|----|------------------|
| Windows | `%APPDATA%\com.voiceflow.app\models\` |
| macOS | `~/Library/Application Support/com.voiceflow.app/models/` |
| Linux | `~/.local/share/com.voiceflow.app/models/` |

You can also download a GGML file manually and place it there — the app
detects it on the next Settings refresh.

## Development Setup

### 1. Install the build toolchain

| Requirement | Version | Why it is needed |
|-------------|---------|------------------|
| Node.js | 18+ (20 LTS recommended) | Vite/React frontend |
| npm | bundled with Node | JavaScript dependencies |
| Rust | stable, 1.77.2+ | Tauri backend |
| C/C++ compiler | MSVC 2022 / clang / gcc | compiles whisper.cpp |
| CMake | 3.16+ | whisper.cpp build |
| clang / libclang | recent | whisper-rs bindgen step |
| pkg-config + OpenSSL headers | Linux | Tauri and `ureq` TLS |
| WebView2 | Windows 10/11 | Tauri runtime |

If you already build Tauri v2 apps you likely have all of this. The
canonical, always-current package list lives at
[Tauri v2 prerequisites](https://docs.tauri.app/start/prerequisites/).

#### Windows 10/11

Requires Windows 10/11 x64, the Microsoft C++ Build Tools, and the WebView2
runtime (preinstalled on Windows 10/11; install the Evergreen runtime if it
is missing).

```powershell
winget install --id Git.Git
winget install --id Microsoft.VisualStudio.2022.BuildTools `
  --override "--wait --quiet --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
winget install --id Rustlang.Rustup
winget install --id OpenJS.NodeJS.LTS
winget install --id Kitware.CMake
rustup default stable-msvc
```

Close and reopen the terminal afterwards so the updated `PATH` is picked up.

#### macOS

```bash
xcode-select --install          # clang, make, git
brew install cmake node
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Apple Silicon users can optionally enable Metal GPU inference later (see
[macOS](#macos)).

#### Linux — Arch

```bash
# Build toolchain
sudo pacman -S --needed base-devel cmake clang pkgconf openssl nodejs npm rust

# Tauri v2 / WebKitGTK runtime + build headers
sudo pacman -S --needed webkit2gtk-4.1 gtk3 libayatana-appindicator librsvg alsa-lib
```

#### Linux — Ubuntu / Debian

```bash
sudo apt update
sudo apt install -y build-essential cmake clang libclang-dev curl file \
  libssl-dev pkg-config libwebkit2gtk-4.1-dev libgtk-3-dev \
  libayatana-appindicator3-dev librsvg2-dev libasound2-dev

# Node 18+ (Ubuntu 22.04's apt Node is too old):
curl -fsSL https://deb.nodesource.com/setup_20.x | sudo -E bash -
sudo apt install -y nodejs

# Rust
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Ubuntu 22.04+ and Debian 12+ ship `libwebkit2gtk-4.1-dev`. On older
releases, upgrade or use the Tauri prerequisites guide.

#### Linux — Fedora

```bash
sudo dnf install -y gcc-c++ make cmake clang clang-devel \
  pkgconf-pkg-config openssl-devel webkit2gtk4.1-devel gtk3-devel \
  libappindicator-gtk3-devel librsvg2-devel alsa-lib-devel nodejs npm

# Rust
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

### 2. Clone and install frontend dependencies

```bash
git clone https://github.com/kalactor/VoiceFlow.git
cd VoiceFlow
npm install
```

`npm install` also installs the Tauri CLI locally, so no global `cargo
install tauri-cli` is needed.

### 3. Run in development

```bash
npm run tauri dev
```

This starts Vite on `http://localhost:1420` and builds/launches the Rust app.
The first build compiles whisper.cpp and takes several minutes; later builds
are incremental. On a fresh install Settings opens automatically and
downloads the base model; after that the app starts hidden and you open
Settings from the tray / menu-bar icon.

The equivalent direct invocation is `npm run tauri -- dev`.

### 4. Build a release

CPU-only builds work on Windows, Linux, and macOS with no GPU toolkit
(multi-threaded OpenMP inference). Use the per-platform scripts:

```bash
# Linux: Debian, RPM, AppImage
npm run build:linux:cpu
npm run build:linux:cuda

# Linux: native Arch packages (build the matching binary first)
npm run build:arch:cpu
npm run build:arch:cuda

# All Linux artifacts, checksums included
npm run build:linux:release
```

```powershell
# Windows: NSIS setup .exe and MSI
npm run build:windows:cpu
npm run build:windows:cuda
```

Outputs:

| OS | CPU output | CUDA output |
|----|------------|-------------|
| Windows | `src-tauri/target/release/bundle/nsis/*-setup.exe`, `bundle/msi/*.msi` | same paths, built with `--features cuda` |
| Linux | `bundle/deb/*.deb`, `bundle/rpm/*.rpm`, `bundle/appimage/*.AppImage` | same paths, built with `--features cuda` |
| Arch | `release/arch-cpu/*.pkg.tar.zst` | `release/arch-cuda/*.pkg.tar.zst` |

The CI release workflow performs the same builds on `windows-2022` and
`ubuntu-22.04`, repackages the Linux binaries as Arch packages in a clean
Arch container, and installs the CPU RPM in a clean Fedora container to verify
its dependencies.

Add `--features cuda` (Windows/Linux + NVIDIA) or `--features metal`
(macOS Apple Silicon) for GPU inference — see the next section.

### 5. First-run checklist

1. The tray / menu-bar icon appears.
2. Settings → microphone is selected and a model finishes downloading.
3. Holding the shortcut shows the overlay and a live timer.
4. Releasing it shows “Transcribing…”, then the transcript appears in the
   focused text field.
5. If insertion fails, the transcript remains on the clipboard — see
   [Troubleshooting](#troubleshooting).

### Runtime packages (Linux, end users)

These are needed to *use* the app, not to build it. Details and compositor
rules are in [Linux / Wayland](#linux--wayland).

| Need | Hyprland / Sway / wlroots | KDE / GNOME Wayland | X11 |
|------|---------------------------|---------------------|-----|
| Global hotkey | `xdg-desktop-portal` + compositor portal backend | same | built in |
| Auto-paste | `wtype` (or `dotool` / `ydotool`) | `dotool` or `ydotool` (needs `ydotoold`) | built in |
| Clipboard | built in (data-control protocol); `wl-clipboard` optional for testing | same | built in |
| Tray icon | any StatusNotifierItem host (Waybar, Noctalia, KDE) | KDE native; GNOME needs the AppIndicator extension | SNI host |
| Overlay | Hyprland window rule (required) | floating/position rules recommended | none |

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
npm run tauri dev -- --features cuda
```

Or build the release installer with GPU enabled:

```powershell
npm run tauri build -- --features cuda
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
npm run tauri dev -- --features cuda

# Release build
npm run tauri build -- --features cuda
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

Model status refreshes automatically. Ensure the file is in the app data models directory and uses the exact filename from the table above (`ggml-base-q5_1.bin`, `ggml-large-v3-turbo-q5_0.bin`, …). Legacy FP16 files are searched only for tiny, base, and small.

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

### Nothing happens when I press the shortcut (Linux Wayland)

Check the session and the portal:

```bash
echo "$XDG_SESSION_TYPE $XDG_CURRENT_DESKTOP $WAYLAND_DISPLAY"
systemctl --user status xdg-desktop-portal xdg-desktop-portal-hyprland
hyprctl globalshortcuts   # Hyprland: should list com.voiceflow.app:voiceflow-record
```

The portal only *registers* the shortcut — the compositor assigns the key.
On Hyprland bind it explicitly:

```ini
bind = CTRL SHIFT, F12, global, com.voiceflow.app:voiceflow-record
```

On Sway/river (no GlobalShortcuts portal), use compositor-native binds with
`--toggle-record`; see
[Compositor-native binds](#compositor-native-binds-alternative-any-compositor).

### Auto-paste does not work (Linux Wayland)

- **Hyprland / Sway / wlroots** — install `wtype`.
- **GNOME / KDE Wayland** — install `dotool` (add your user to the `input`
  group) or `ydotool` (start the `ydotoold` daemon).
- Set **Settings → Paste method → auto**, or pin one backend to test it in
  isolation.
- The log shows `paste: attempting backend=…` and `paste: succeeded …`. If
  every backend fails, the transcript stays on the clipboard and the overlay
  tells you to paste manually.

### Overlay opens as a normal tiled window (Linux)

The overlay is a 200×44 window, so on tiling compositors it needs a rule to
float, pin, and unfocus it. If it suddenly appears as a regular window,
check that the rule still matches the app after an upgrade: the window
class is `voiceflow` (it was `voiceflow-tauri` before the executable was
renamed), and the title is `VoiceFlow Overlay`. Matching the title alone is
the most stable option. Verify while recording with:

```bash
hyprctl clients | grep -A2 -i voiceflow
```

### Overlay is transparent, ghosted, or square (Linux)

The overlay is an opaque 200×44 window; the compositor has to clip it into
the capsule and keep it fully opaque. Apply the Hyprland rule from
[Hyprland window rules](#hyprland-window-rules-recording-overlay) — in
particular `rounding = 22`, `opacity = "1.0 override 1.0 override"`, and
`no_dim`. Without compositor rounding the overlay appears as a dark
rectangle on Wayland. On other Wayland compositors, add an equivalent
rounded-corner rule if the compositor supports one.

### macOS: transcript is copied but not pasted

Grant Accessibility permission: **System Settings → Privacy & Security →
Accessibility → VoiceFlow**, then restart the app. The transcript is still
copied to the clipboard when permission is missing.

### Build fails with “CMake not installed” or bindgen errors

Install `cmake` and `clang` / `libclang`:

```bash
# Arch
sudo pacman -S --needed cmake clang
# Ubuntu / Debian
sudo apt install cmake clang libclang-dev
# Fedora
sudo dnf install cmake clang clang-devel
# macOS
brew install cmake
```

### App window is blank or crashes on Linux (NVIDIA)

The app sets `WEBKIT_DISABLE_DMABUF_RENDERER=1` on Linux unless you override
it, because WebKitGTK's dmabuf renderer can kill the Wayland client with
`Error 71`. If you launch VoiceFlow through a wrapper or desktop file that
sets that variable to `0`, remove the override. If a window still paints
incorrectly, include the WebKitGTK version and GPU driver in a bug report.

### First launch shows no window

After the first run (when a model already exists) VoiceFlow is a tray app and
deliberately starts hidden. Open the tray / menu-bar icon and choose
**Settings**. Closing Settings only hides it; use **Quit** in the tray menu
to exit. On a truly fresh install the Settings window opens automatically to
download the base model.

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

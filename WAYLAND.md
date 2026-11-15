# VoiceFlow on Wayland — Phased Implementation Plan

> Research report + build plan. Status: ALL PHASES DONE (0–3, verified live
> on Arch+Hyprland 2026-09-07 — see per-phase notes), plus follow-up fixes
> below. Start work with: "read WAYLAND.md and implement Phase N".
>
> ## Follow-up fixes
> - Mic list curation (`mics.rs`): hide ALSA outputs/route aliases, friendly
>   names for real inputs; `record_audio` falls back to default on stale ids.
> - `CustomSelect` dropdown: capped height + scroll, flip-up, truncation.
> - Main-window show on Wayland sends no focus requests at all
>   (`tray::show_main_window`): `set_focus()`/`unminimize()` on a fresh map
>   raced the surface configure handshake and killed the client with fatal
>   Error 71 — and the calls report `Ok` before the async kill, so it can't
>   be caught, only avoided. Hidden windows get `show()` alone, minimized
>   ones get `unminimize()` (already-configured surface, safe), visible ones
>   are left untouched; X11/Win/macOS unchanged.
> Primary target compositor: **Hyprland** (Arch). Secondary: GNOME/KDE, X11 (no regressions).

## 0. Context

VoiceFlow's Linux-incompatible pieces (all fine on Windows/macOS/X11):

| Subsystem | Current impl | Wayland status |
|---|---|---|
| Global hotkey | `tauri-plugin-global-shortcut` → `global-hotkey` crate (**X11-only**, upstream issue open since 2022) | ❌ dead |
| Paste (key inject) | `enigo 0.3` via X11/XTest | ❌ dead on pure Wayland |
| Clipboard set | `arboard 3`, X11 backend | ⚠️ flaky under XWayland |
| Tray icon | Tauri AppIndicator/SNI | ⚠️ works only if hosted (e.g. waybar `tray` module); click events unsupported on Linux |
| Overlay pin/position | `always_on_top` + `set_position` + off-screen parking | ❌ silently no-op on Wayland (Tauri #14913) |
| Mic capture (`cpal`), Whisper, settings/history/dictionary | — | ✅ untouched |

Key facts established during research (Sept 2026):

- Hyprland implements: GlobalShortcuts portal (`hyprland-global-shortcuts-v1` via XDPH),
  `zwp_virtual_keyboard_manager_v1`, `zwp_input_method_manager_v2`,
  `zwlr_data_control_manager_v1`, `wlr-layer-shell` (v5). Best-case compositor.
- GNOME/Mutter and KDE/KWin do **NOT** implement virtual-keyboard → `wtype` fails there
  with "Compositor does not support the virtual keyboard protocol".
- `wtype` ✅ Hyprland/Sway/wlroots/Weston. `dotool`/`ydotool` (kernel uinput) work
  everywhere but need `input` group / udev rule (`dotool`, daemonless) or root daemon
  (`ydotoold`). New `wdotool` (libei+portal) is promising but early — watch only.
- Reference implementations doing exactly our job: **Handy** (Tauri+Whisper, Wayland
  support merged July 2026 in PR #1568: evdev hotkey + `ydotool`→`dotool`→`wtype`
  fallback chain gated on session detection) and **voxtype** (FAQ documents the same
  `wtype`→`dotool`→`ydotool` chain + compositor-native keybindings + evdev fallback).
- `arboard` has a `wayland-data-control` feature (prioritized over X11, auto-fallback).
  Present in arboard 3.x.
- `ashpd` crate exposes `org.freedesktop.portal.GlobalShortcuts` (create session →
  bind → Activated/Deactivated signals). Works on Hyprland/KDE, recent GNOME only,
  NOT on Sway/river (portal-wlr issue open).
- Tauri windows can never be layer-shell; `set_position`/`always_on_top` no-op.
  Hyprland-side fix exists with zero code: `windowrulev2 = float, pin, …` rules.
- Interim escape hatch (no code): `GDK_BACKEND=x11` forces XWayland → everything
  current works. Use as the testing baseline, not the product.

## Phase 0 — Docs only (no code)

Goal: best possible Hyprland experience before touching Rust.

1. `README.md` → new "Linux / Wayland" section:
   - Required packages (Arch): `wtype` (or `dotool`), `wl-clipboard`,
     `xdg-desktop-portal`, `xdg-desktop-portal-hyprland`, `waybar` (optional tray).
   - Portal health check commands:
     `systemctl --user status xdg-desktop-portal xdg-desktop-portal-hyprland`,
     `busctl --user list | grep -i portal`, required env
     (`XDG_CURRENT_DESKTOP=Hyprland`, `XDG_SESSION_TYPE=wayland`).
   - Hyprland window rules for the overlay (float + pin + no focus steal),
     matched on the `voiceflow-overlay` window title/class.
   - Waybar `tray` module snippet for the tray icon.
   - Wayland limitations callout (paste backends, no always-on-top guarantee).
2. Acceptance: a fresh Arch+Hyprland user can follow the doc and dictate
   (via XWayland fallback until Phase 1 lands).

## Phase 1 — Paste that works (small Rust)

> Status (2026-09-07): IMPLEMENTED. `src-tauri/src/platform.rs` (session
> detection + unit tests), `injector.rs` shell-out chain, `arboard` +
> `wayland-data-control`, copy-only degradation onto the overlay error pill,
> Settings → General → Output → Paste method selector. Verified live on
> Arch+Hyprland: record → Whisper base in 1.7 s → `pasted via wtype` into a
> GTK app; fallback order + all-fail degradation covered by fake-binary unit
> tests; enigo path preserved verbatim for X11.

Goal: transcription reliably lands in the focused app on Wayland; graceful
degradation when it can't.

1. Session/compositor detection (new `src-tauri/src/platform.rs` or inside
   `injector.rs`): read `XDG_SESSION_TYPE` / `WAYLAND_DISPLAY` /
   `XDG_CURRENT_DESKTOP`. Return enum `{ X11, WaylandHyprlandWlroots, WaylandGnomeKde, WaylandOther }`.
2. Paste backend chain in `injector.rs` (shell out via `std::process::Command`,
   no new Rust deps — mirrors Handy #1568):
   - Hyprland/wlroots: `wtype` → `dotool` → `ydotool` → give up.
   - GNOME/KDE Wayland: `dotool` → `ydotool` → give up. (Never `wtype` first.)
   - X11 / other: existing enigo path, unchanged.
   - Each step logs success/failure at debug; first working backend wins per
     recording (probe order is cheap; cache the winner per session if desired).
   - Keep clipboard set/restore logic as-is (arboard), only the Ctrl+V keypress
     (and any direct-type fallback) goes through the chain.
3. `Cargo.toml`: `arboard` gains `wayland-data-control` feature. No other dep changes.
4. Degradation: if every backend fails, fall back to copy-only and surface it on
   the overlay error pill (already built) instead of failing silently.
5. Optional settings (only if cheap): paste-backend selector
   (`Auto / wtype / dotool / ydotool / Clipboard only`) in Settings → General →
   Output; default `Auto`.
6. Acceptance matrix (each on Hyprland + one GNOME or KDE check):
   `wtype`-present, `wtype`-absent-with-`dotool`, neither-present (→ copy-only +
   overlay message), X11 regression (enigo path untouched).

## Phase 2 — Hotkey that fires (medium Rust)

> Status (2026-09-07): IMPLEMENTED, both tracks. Portal: `src-tauri/src/portal.rs`
> (`register_host_app` + auto `NoDisplay` `.desktop` for the portal-1.21
> app-id requirement, trigger conversion, generation-guarded rebind,
> plugin fallback under XWayland). CLI: `--toggle-record` /
> `--start-recording` / `--stop-recording` via single-instance forwarding.
> Verified live on Arch+Hyprland: portal register+bind+listen, compositor
> `global` dispatch → Activated → toggle start/stop → transcribe → wtype
> paste; all three CLI flags; cold (fresh-launch) binds. Learnings:
> Hyprland assigns NO trigger itself — key must be bound compositor-side to
> `global, com.voiceflow.app:voiceflow-record` (preferred_trigger ignored
> there; used by KDE/GNOME). Hold-mode physical press/release still needs
> that user bind; overlay steals focus without a `nofocus` rule (paste then
> lands in the overlay — add `nofocus` to the Phase-0 rule).

Goal: recording starts/stops from a global hotkey on Wayland.

1. Preferred: `ashpd` GlobalShortcuts portal (new optional dep `ashpd`).
   Create session → bind configured hotkey → map Activated/Deactivated signals to
   existing `request_stop_recording()` / `do_recording()` paths. Scope to
   Hyprland/KDE (and GNOME where supported); keep `tauri-plugin-global-shortcut`
   for X11/Windows/macOS.
2. Zero-permission alternative (document + tiny CLI surface): Hyprland `bind = …,
   exec, voiceflow record toggle` style trigger. Requires adding a CLI arg /
   single-instance `--toggle-record`-style command that reuses the recording
   pipeline. Works on every compositor with native bindings (Sway/River too).
3. Last resort: evdev `/dev/input` reader behind `input`-group docs (Handy model).
   Only if portal coverage proves insufficient in testing.
4. Acceptance: hold-mode (press/release) AND toggle-mode both fire from a cold
   boot on Hyprland with only stock Arch packages + Phase-0 portal health green.
   No regression on X11/Windows/macOS (feature-gated/`cfg(target_os)`).

## Phase 3 — Overlay & tray polish (optional, defer)

> Status (2026-09-07): IMPLEMENTED the in-scope item. Overlay uses
> show/hide on Wayland (`platform::overlay_uses_show_hide`, `hide_overlay`)
> instead of move/park/position; verified live via `hyprctl clients`:
> absent before recording, present during (`title: VoiceFlow Overlay`,
> `class: voiceflow-tauri`), absent after — including a reuse cycle.
> Tray needed no code (already dynamic cross-platform; hosting docs in
> README). `wdotool` re-checked 2026-09-07: v0.5.3, "early but usable",
> KDE/GNOME backends still experimental — stays watch-only, current
> `wtype`→`dotool`→`ydotool` chain stands. `gtk4-layer-shell` helper
> remains out of scope (unneeded). Residual user-side item: overlay
> steals focus without a `nofocus` window rule — add it to the Phase-0
> rule (README snippet already includes it).

1. Overlay on Wayland: replace move/park/position with show/hide + compositor
   placement when a Wayland session is detected (`set_position`/`always_on_top`
   no-op there). Document Hyprland pin rules (Phase 0) as the real fix.
   A separate `gtk4-layer-shell` helper is explicitly OUT OF SCOPE unless
   Phases 0–2 prove insufficient.
2. Tray as bar indicator (platform-agnostic, DONE INDEPENDENTLY — see
   "Dynamic tray" below): the tray icon/title/tooltip/menu already reflect
   recording state on all platforms, so Noctalia/waybar users get a live
   bar indicator with zero shell-specific code. Remaining Wayland-only work is
   just hosting docs (Waybar `tray` module / Noctalia tray widget).
3. Revisit `wdotool`/enigo-Wayland-backend maturity once per release cycle.

### Dynamic tray (implemented, all platforms)

`src-tauri/src/tray.rs` owns state rendering; `lib.rs` `do_recording()` calls
into it at each transition. No frontend involvement.

| State | Icon | Title | Tooltip | Menu delta |
|---|---|---|---|---|
| Idle | app icon | none | `VoiceFlow` | Settings / Quit |
| Recording | app icon + red badge | `● MM:SS` (1 Hz) | `Recording…` | + Stop recording |
| Transcribing | app icon + accent badge | none | `Transcribing…` | + Stop recording |
| Done (1.2 s) | app icon + green badge | none | `N words in Xs` | back to idle menu |
| Error (1.8 s) | app icon + red badge | none | error message | back to idle menu |

- Badge variants are generated at runtime from the embedded PNG with the
  `image` crate (already a dependency) — no new assets.
- Timer title is driven by a 1 s thread spawned in `do_recording()` that exits
  when the recording guard drops. Title updates are best-effort (`ok()`).
- Linux caveat (Tauri-documented): tray *click* events don't fire — state
  changes and Stop flow through the right-click menu, never left-click.
- Follow-up (optional): indicator-surface setting (Pill / Tray / Both).

## Explicit non-goals

- Waiting on upstream Tauri global-shortcut Wayland support (stalled since 2022).
- enigo's experimental Wayland backend (fights ibus/fcitx5 for a singleton slot).
- RemoteDesktop-portal keystroke injection (per-use consent dialogs kill a
  dictation loop).
- libei direct integration (immature).
- Flatpak/Snap packaging in Phases 0–2 (portal story changes there; revisit later).
- `.deb`/AppImage release builds until Phase 1 acceptance passes on Hyprland.

## References

- Handy Wayland PR #1568 (merged pattern to copy), Handy #140/#429/#522/#949/#1549/#1555/#1560, voxtype FAQ (fallback chain + compositor matrix).
- `tauri-apps/global-hotkey#28`, `tauri-apps/tauri#3578`, `plugins-workspace#3267`,
  `tauri#3117` (always-on-top), `tauri#14913` (set_position no-op), `tauri#15913`
  (layer-shell request), `tao#1134`.
- enigo README (Wayland/libei behind flags, buggy) + `enigo#336` (Hyprland/Chromium).
- arboard README/docs (X11 default, `wayland-data-control` feature, ownership caveats).
- `ashpd` docs (`desktop::global_shortcuts`), portal spec v2.
- Hyprland wiki (XDPH incl. GlobalShortcuts portal), Arch forum XDPH threads,
  wayland.app protocol matrix (ext-data-control-v1, wlr-data-control, layer-shell).
- `wdotool` (watch), `wtype`/`ydotool`/`dotool` docs, Ubuntu virtual-keyboard gist.

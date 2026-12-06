//! Phase 2: global recording shortcut via the
//! `org.freedesktop.portal.GlobalShortcuts` portal (Linux Wayland only).
//!
//! `tauri-plugin-global-shortcut` is `X11`-only, so on Wayland sessions the
//! app binds its hotkey through the desktop portal instead (Hyprland via
//! `xdg-desktop-portal-hyprland`, KDE/GNOME where supported). Portal
//! `Activated`/`Deactivated` signals map onto the same press/release
//! handlers as the plugin path, so hold-mode and toggle-mode behave
//! identically.
//!
//! If the portal bind fails (e.g. Sway/river, whose portal backend lacks
//! `GlobalShortcuts`), the task falls back to the plugin registration, which
//! still works under `XWayland` — and compositor-native binds can drive
//! recording through the `--toggle-record` / `--start-recording` /
//! `--stop-recording` CLI flags (see `crate::handle_cli_args`).
#![cfg(target_os = "linux")]

use ashpd::desktop::global_shortcuts::{
    BindShortcutsOptions, GlobalShortcuts, NewShortcut,
};
use ashpd::desktop::CreateSessionOptions;
use futures_util::{FutureExt, StreamExt};
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::{AppHandle, Manager};

/// Shortcut id used for the record binding (stable across rebinds so the
/// portal replaces the trigger instead of accumulating shortcuts).
pub const PORTAL_SHORTCUT_ID: &str = "voiceflow-record";

/// Application id for portal registration. Must stay in sync with
/// `identifier` in `tauri.conf.json` (and, once installed, with the
/// `<id>.desktop` file name) — the portal keys permissions off it.
pub const PORTAL_APP_ID: &str = "com.voiceflow.app";

/// Whether `contents` looks like the desktop entry written by
/// [`ensure_desktop_file`] (rather than a packaged or hand-written file).
fn is_generated_desktop_entry(contents: &str) -> bool {
    contents.contains("NoDisplay=true") && contents.contains("Comment=VoiceFlow voice dictation")
}

/// Ensure `<app-id>.desktop` exists so the portal can resolve app info.
/// Packaged installs ship their own; from-source/dev runs don't, and newer
/// portals refuse `Register` without one ("App info not found"). Mirrors
/// the Kando approach: a `NoDisplay=true` entry (stays out of launchers
/// but remains resolvable — `Hidden=true` entries are skipped by the
/// lookup) with `Exec` pointing at the running binary.
///
/// An existing file is left alone unless it is the entry this function
/// generated earlier and its `Exec` now points at a different binary (for
/// example after the executable was renamed). That keeps hand-written or
/// packaged entries untouched while letting source builds self-heal.
pub fn ensure_desktop_file() {
    let filename = format!("{PORTAL_APP_ID}.desktop");
    let data_dirs = std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .into_iter()
        .chain(std::env::var_os("HOME").map(|h| {
            let mut p = std::path::PathBuf::from(h);
            p.push(".local/share");
            p
        }))
        .map(|mut d| {
            d.push("applications");
            d.push(&filename);
            d
        })
        .collect::<Vec<_>>();
    // Also respect system-installed entries.
    for dir in ["/usr/share/applications", "/usr/local/share/applications"] {
        let mut p = std::path::PathBuf::from(dir);
        p.push(&filename);
        if p.is_file() {
            return;
        }
    }
    let existing = data_dirs.iter().find(|p| p.is_file()).cloned();
    let Some(target) = existing.or_else(|| data_dirs.into_iter().next()) else {
        tracing::warn!("portal: cannot resolve applications dir for desktop file");
        return;
    };
    let exe = std::env::current_exe()
        .map_or_else(|_| "voiceflow".to_string(), |p| p.display().to_string());
    let contents = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Version=1.0\n\
         Name=VoiceFlow\n\
         Comment=VoiceFlow voice dictation\n\
         Exec={exe}\n\
         Terminal=false\n\
         Categories=Utility;\n\
         NoDisplay=true\n"
    );
    if target.is_file() {
        match std::fs::read_to_string(&target) {
            Ok(current) => {
                if !is_generated_desktop_entry(&current) || current == contents {
                    return;
                }
                tracing::info!(
                    "portal: refreshing generated desktop entry at {}",
                    target.display()
                );
            }
            Err(e) => {
                tracing::warn!("portal: cannot read existing desktop file: {e}");
                return;
            }
        }
    }
    if let Some(parent) = target.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            tracing::warn!("portal: cannot create applications dir");
            return;
        }
    }
    match std::fs::write(&target, contents) {
        Ok(()) => {
            tracing::info!("portal: wrote {}", target.display());
            // Refresh the desktop-entry cache so the portal resolves the
            // new id on this same launch (best-effort).
            if let Some(dir) = target.parent() {
                let _ = std::process::Command::new("update-desktop-database")
                    .arg(dir)
                    .output();
            }
        }
        Err(e) => tracing::warn!("portal: cannot write desktop file: {e}"),
    }
}

/// State for (re)binding across hotkey changes. Each bind owns a portal
/// session for its generation; superseded tasks exit their signal loop and
/// drop their session. (Abandoned portal sessions linger server-side until
/// app exit — hotkey changes are rare enough for this to be acceptable.)
pub struct PortalHotkeyState {
    generation: AtomicU64,
}

impl Default for PortalHotkeyState {
    fn default() -> Self {
        Self {
            generation: AtomicU64::new(0),
        }
    }
}

/// Convert our `Ctrl+Shift+Space` hotkey format to the portal trigger
/// format (`CTRL+SHIFT+space`): uppercase modifiers, xkbcommon keysyms.
/// Pure function — unit-tested.
pub fn hotkey_to_portal_trigger(hotkey: &str) -> String {
    hotkey
        .split('+')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|part| {
            let lower = part.to_ascii_lowercase();
            match lower.as_str() {
                "ctrl" | "control" => "CTRL".to_string(),
                "alt" => "ALT".to_string(),
                "shift" => "SHIFT".to_string(),
                "super" | "meta" | "win" | "cmd" => "LOGO".to_string(),
                "altgr" => "ALTGR".to_string(),
                _ => portal_key_name(part),
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// Map the main key to its xkbcommon name. Covers everything the Settings
/// hotkey capture can produce; unknown names pass through and the portal
/// rejects them with a clear error.
fn portal_key_name(part: &str) -> String {
    let lower = part.to_ascii_lowercase();
    // Function keys: F1..F24 already in xkb case.
    if (lower.len() == 2 || lower.len() == 3)
        && lower.as_bytes()[0] == b'f'
        && lower[1..].chars().all(|c| c.is_ascii_digit())
    {
        return lower.to_ascii_uppercase();
    }
    // Single characters: letters lowercase, digits/symbols as-is.
    if part.chars().count() == 1 {
        return lower;
    }
    match lower.as_str() {
        "space" => "space".to_string(),
        "return" | "enter" => "Return".to_string(),
        "tab" => "Tab".to_string(),
        "backspace" => "BackSpace".to_string(),
        "escape" | "esc" => "Escape".to_string(),
        "delete" | "del" => "Delete".to_string(),
        "insert" | "ins" => "Insert".to_string(),
        "home" => "Home".to_string(),
        "end" => "End".to_string(),
        "pageup" => "Page_Up".to_string(),
        "pagedown" => "Page_Down".to_string(),
        "up" => "Up".to_string(),
        "down" => "Down".to_string(),
        "left" => "Left".to_string(),
        "right" => "Right".to_string(),
        _ => part.to_string(),
    }
}

/// (Re)bind `hotkey` through the portal: bumps the generation so any
/// previous bind task exits, then spawns the new bind task. Fire-and-forget
/// (D-Bus round-trips, possibly with a consent dialog, must never block
/// settings saves or startup).
pub fn spawn_bind(app: &AppHandle, hotkey: String) {
    let generation = app
        .state::<std::sync::Mutex<PortalHotkeyState>>()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .generation
        .fetch_add(1, Ordering::SeqCst)
        + 1;
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        bind_task(handle, hotkey, generation).await;
    });
}

async fn bind_task(app: AppHandle, hotkey: String, generation: u64) {
    if is_superseded(&app, generation) {
        return;
    }
    let trigger = hotkey_to_portal_trigger(&hotkey);
    tracing::info!(hotkey = %hotkey, trigger = %trigger, "portal: binding global shortcut");

    // Portal 1.21+ rejects host (non-sandboxed) apps without a registered
    // app id ("An app id is required"). Register first; harmless if the
    // portal predates the requirement.
    match ashpd::AppID::try_from(PORTAL_APP_ID) {
        Ok(app_id) => {
            // A just-written .desktop file can take a moment to show up in
            // the portal's app cache (first run after install). Retry
            // briefly before giving up and falling back.
            let mut last_err = None;
            for attempt in 0..3 {
                match ashpd::register_host_app(app_id.clone()).await {
                    Ok(()) => {
                        last_err = None;
                        break;
                    }
                    Err(e) => {
                        last_err = Some(e);
                        if attempt < 2 {
                            std::thread::sleep(std::time::Duration::from_millis(250));
                        }
                    }
                }
            }
            if let Some(e) = last_err {
                tracing::warn!("portal: register_host_app failed ({e}); bind will likely fail too");
            }
        }
        Err(e) => {
            tracing::warn!("portal: invalid app id ({e})");
            return;
        }
    }

    let proxy = match GlobalShortcuts::new().await {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!("portal: GlobalShortcuts unavailable ({e}); trying plugin fallback (works under XWayland)");
            fallback_to_plugin(&app, &hotkey);
            return;
        }
    };
    let session = match proxy.create_session(CreateSessionOptions::default()).await {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!("portal: create_session failed ({e}); trying plugin fallback (works under XWayland)");
            fallback_to_plugin(&app, &hotkey);
            return;
        }
    };
    let shortcut = NewShortcut::new(PORTAL_SHORTCUT_ID, "VoiceFlow: hold to dictate")
        .preferred_trigger(trigger.as_str());
    // Awaiting the bind call itself waits for the portal round-trip
    // (including any consent dialog); `response()` then just unwraps it.
    let request = match proxy
        .bind_shortcuts(&session, &[shortcut], None, BindShortcutsOptions::default())
        .await
    {
        Ok(request) => request,
        Err(e) => {
            tracing::warn!("portal: bind_shortcuts failed ({e}); trying plugin fallback (works under XWayland)");
            fallback_to_plugin(&app, &hotkey);
            return;
        }
    };
    match request.response() {
        Ok(reply) => {
            let assigned = reply
                .shortcuts()
                .iter()
                .find(|s| s.id() == PORTAL_SHORTCUT_ID)
                .map(|s| s.trigger_description().to_string())
                .unwrap_or_default();
            if assigned.is_empty() {
                // Normal on Hyprland: the compositor owns trigger assignment.
                // Still listen — Activated fires whenever the compositor
                // triggers the shortcut (e.g. via a `global` dispatcher bind
                // for `{PORTAL_APP_ID}:{PORTAL_SHORTCUT_ID}` — see README).
                tracing::info!(
                    "portal: shortcut registered; assign its trigger compositor-side \
                     (Hyprland: bind a key to `global, {PORTAL_APP_ID}:{PORTAL_SHORTCUT_ID}`)"
                );
            } else {
                tracing::info!("portal: bound '{hotkey}' as '{assigned}'");
            }
        }
        Err(e) => {
            tracing::warn!("portal: bind request failed ({e}); trying plugin fallback");
            fallback_to_plugin(&app, &hotkey);
            return;
        }
    }

    let mut activated = match proxy.receive_activated().await {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!("portal: Activated stream failed ({e})");
            return;
        }
    };
    let mut deactivated = match proxy.receive_deactivated().await {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!("portal: Deactivated stream failed ({e})");
            return;
        }
    };

    tracing::info!("portal: listening for shortcut press/release");
    loop {
        if is_superseded(&app, generation) {
            tracing::debug!("portal: superseded by newer bind, exiting signal loop");
            return;
        }
        futures_util::select! {
            event = activated.next().fuse() => {
                let Some(signal) = event else {
                    tracing::warn!("portal: Activated stream ended");
                    return;
                };
                if signal.shortcut_id() == PORTAL_SHORTCUT_ID {
                    tracing::debug!("portal: Activated");
                    crate::handle_shortcut_pressed(&app);
                }
            }
            event = deactivated.next().fuse() => {
                let Some(signal) = event else {
                    tracing::warn!("portal: Deactivated stream ended");
                    return;
                };
                if signal.shortcut_id() == PORTAL_SHORTCUT_ID {
                    tracing::debug!("portal: Deactivated");
                    crate::handle_shortcut_released(&app);
                }
            }
        }
    }
}

fn is_superseded(app: &AppHandle, generation: u64) -> bool {
    app.state::<std::sync::Mutex<PortalHotkeyState>>()
        .lock()
        .map_or(true, |s| s.generation.load(Ordering::SeqCst) != generation)
}

/// Last-resort fallback when the portal cannot bind: the X11 plugin path.
/// Dead on pure Wayland, but functional under `XWayland` (and harmless to
/// attempt — failure is a logged warning, as on first launch today).
#[cfg(desktop)]
fn fallback_to_plugin(app: &AppHandle, hotkey: &str) {
    if let Err(e) = crate::register_recording_shortcut(app, hotkey) {
        tracing::warn!("plugin fallback also failed for '{hotkey}': {e}. \
            Use compositor-native binds with `voiceflow --toggle-record` (see README).");
    } else {
        tracing::info!("plugin fallback registered '{hotkey}' (XWayland mode)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_hotkeys_convert() {
        assert_eq!(hotkey_to_portal_trigger("Ctrl+Shift+F12"), "CTRL+SHIFT+F12");
        assert_eq!(hotkey_to_portal_trigger("Ctrl+Shift+Space"), "CTRL+SHIFT+space");
        assert_eq!(hotkey_to_portal_trigger("Ctrl+Alt+R"), "CTRL+ALT+r");
    }

    #[test]
    fn modifiers_normalize() {
        assert_eq!(hotkey_to_portal_trigger("ctrl+shift+f12"), "CTRL+SHIFT+F12");
        assert_eq!(hotkey_to_portal_trigger("Cmd+Shift+F12"), "LOGO+SHIFT+F12");
        assert_eq!(hotkey_to_portal_trigger("Control+Alt+Delete"), "CTRL+ALT+Delete");
    }

    #[test]
    fn special_keys_map_to_xkb_names() {
        assert_eq!(hotkey_to_portal_trigger("Alt+Return"), "ALT+Return");
        assert_eq!(hotkey_to_portal_trigger("Alt+Enter"), "ALT+Return");
        assert_eq!(hotkey_to_portal_trigger("Alt+Space"), "ALT+space");
        assert_eq!(hotkey_to_portal_trigger("Ctrl+Esc"), "CTRL+Escape");
        assert_eq!(hotkey_to_portal_trigger("Ctrl+Up"), "CTRL+Up");
    }

    #[test]
    fn empty_segments_ignored() {
        assert_eq!(hotkey_to_portal_trigger("Ctrl++F12"), "CTRL+F12");
        assert_eq!(hotkey_to_portal_trigger(""), "");
    }

    #[test]
    fn generated_desktop_entry_is_recognized() {
        let generated = "[Desktop Entry]\n\
             Type=Application\n\
             Name=VoiceFlow\n\
             Comment=VoiceFlow voice dictation\n\
             Exec=/usr/bin/voiceflow\n\
             NoDisplay=true\n";
        assert!(is_generated_desktop_entry(generated));
    }

    #[test]
    fn packaged_desktop_entry_is_not_recognized_as_generated() {
        let packaged = "[Desktop Entry]\n\
             Type=Application\n\
             Name=VoiceFlow\n\
             Comment=Local voice dictation\n\
             Exec=voiceflow\n\
             StartupWMClass=voiceflow\n";
        assert!(!is_generated_desktop_entry(packaged));
    }
}

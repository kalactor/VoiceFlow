//! Session/compositor detection for Wayland paste/hotkey backend selection.
//!
//! The legacy `X11`-era stack (`tauri-plugin-global-shortcut`, `enigo`/`XTest`)
//! does not work on pure Wayland. This module classifies the current session
//! so `injector` can pick a working paste backend:
//!
//! - [`SessionKind::X11`] — existing enigo path, unchanged (X11, Windows, macOS).
//! - [`SessionKind::WaylandHyprlandWlroots`] — compositors implementing the
//!   virtual-keyboard protocol: `wtype` → `dotool` → `ydotool`.
//! - [`SessionKind::WaylandGnomeKde`] — no virtual-keyboard protocol, so
//!   `wtype` is never tried first: `dotool` → `ydotool`.
//! - [`SessionKind::WaylandOther`] — unknown Wayland compositor: full chain
//!   (`wtype` first; it fails fast with a clear error where unsupported).

/// Which display-server/compositor family we are running under.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SessionKind {
    X11,
    WaylandHyprlandWlroots,
    WaylandGnomeKde,
    WaylandOther,
}

/// Compositors known to implement `zwp_virtual_keyboard_manager_v1`
/// (Hyprland, Sway and other wlroots-based compositors, Weston).
/// Kept to the set documented in WAYLAND.md; anything else Wayland takes
/// the full chain so `wtype` still gets its chance (it exits non-zero fast
/// where the protocol is missing).
const VIRTUAL_KEYBOARD_DESKTOPS: &[&str] =
    &["hyprland", "sway", "wayfire", "labwc", "river", "weston", "wlroots"];

/// Pure function over the three environment inputs, so the classification
/// is unit-testable without mutating process env.
fn classify(session_type: &str, wayland_display: &str, current_desktop: &str) -> SessionKind {
    let session_type = session_type.trim().to_ascii_lowercase();
    let wayland_display = wayland_display.trim();
    // `XDG_CURRENT_DESKTOP` may be a colon-separated list (e.g. "ubuntu:GNOME").
    let desktops: Vec<String> = current_desktop
        .split(':')
        .map(|d| d.trim().to_ascii_lowercase())
        .filter(|d| !d.is_empty())
        .collect();

    // NOTE: under the `GDK_BACKEND=x11` interim fallback the session is still
    // Wayland — and the *target* app is usually a native Wayland client, so
    // XTest injection still fails there. Classify by session, not toolkit backend.
    let is_wayland =
        session_type == "wayland" || (!wayland_display.is_empty() && session_type != "x11");
    if !is_wayland {
        return SessionKind::X11;
    }

    if desktops
        .iter()
        .any(|d| VIRTUAL_KEYBOARD_DESKTOPS.contains(&d.as_str()))
    {
        return SessionKind::WaylandHyprlandWlroots;
    }
    if desktops.iter().any(|d| {
        d.contains("gnome") || d.contains("kde") || d.contains("plasma") || d == "unity"
    }) {
        return SessionKind::WaylandGnomeKde;
    }
    SessionKind::WaylandOther
}

/// Merge the desktop-identifying env vars into one colon-joined string.
///
/// `XDG_CURRENT_DESKTOP` is the standard, but it can be empty on minimal
/// Debian/Ubuntu setups, custom launchers, or sessions started outside a
/// display manager. `XDG_SESSION_DESKTOP` and `DESKTOP_SESSION` are the
/// common fallbacks (set by GDM/SDDM/systemd), so a KDE/GNOME Wayland
/// session is still recognized and never falls through to `WaylandOther`
/// (which would try `wtype` first — a guaranteed miss on KWin/Mutter).
/// `classify` splits on `:` and lowercases, so joining is safe.
fn merged_desktop_env() -> String {
    ["XDG_CURRENT_DESKTOP", "XDG_SESSION_DESKTOP", "DESKTOP_SESSION"]
        .iter()
        .filter_map(|var| std::env::var(var).ok())
        .filter(|v| !v.trim().is_empty())
        .collect::<Vec<_>>()
        .join(":")
}

/// Read the process environment and classify the current session.
pub fn detect_session() -> SessionKind {
    classify(
        &std::env::var("XDG_SESSION_TYPE").unwrap_or_default(),
        &std::env::var("WAYLAND_DISPLAY").unwrap_or_default(),
        &merged_desktop_env(),
    )
}

/// Linux Wayland session: the compositor owns placement and focus, and
/// several window ops are no-ops or racy there (Tauri #14913). Everything
/// else (X11, Windows, macOS) keeps the legacy window behavior.
pub fn is_linux_wayland() -> bool {
    #[cfg(target_os = "linux")]
    {
        detect_session() != SessionKind::X11
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Whether the global recording shortcut should go through the
/// `org.freedesktop.portal.GlobalShortcuts` portal (Phase 2) instead of
/// `tauri-plugin-global-shortcut` (X11-only).
///
/// Linux Wayland sessions only — X11, Windows and macOS keep the plugin
/// path exactly as before.
pub fn uses_portal_shortcuts() -> bool {
    is_linux_wayland()
}

/// Whether the recording overlay must use show/hide instead of
/// move/park/position (Phase 3).
///
/// `set_position`/`always_on_top` are no-ops on Wayland (Tauri #14913), so
/// parking off-screen would leave the pill visible forever — and the
/// compositor owns placement (Hyprland pin rules in README).
/// Linux Wayland sessions only; everything else keeps the parking path.
pub fn overlay_uses_show_hide() -> bool {
    is_linux_wayland()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn x11_session_is_x11() {
        assert_eq!(classify("x11", "", "KDE"), SessionKind::X11);
        assert_eq!(classify("x11", "", "GNOME"), SessionKind::X11);
    }

    #[test]
    fn empty_env_defaults_to_x11() {
        // Windows/macOS and bare TTYs have none of these vars set:
        // keep the legacy enigo path there.
        assert_eq!(classify("", "", ""), SessionKind::X11);
    }

    #[test]
    fn hyprland_is_wlroots_family() {
        assert_eq!(
            classify("wayland", "wayland-1", "Hyprland"),
            SessionKind::WaylandHyprlandWlroots
        );
    }

    #[test]
    fn sway_and_weston_are_wlroots_family() {
        assert_eq!(
            classify("wayland", "wayland-1", "sway"),
            SessionKind::WaylandHyprlandWlroots
        );
        assert_eq!(
            classify("wayland", "wayland-1", "weston"),
            SessionKind::WaylandHyprlandWlroots
        );
    }

    #[test]
    fn gnome_and_kde_lists() {
        assert_eq!(
            classify("wayland", "wayland-1", "GNOME"),
            SessionKind::WaylandGnomeKde
        );
        // Ubuntu reports a colon-separated list.
        assert_eq!(
            classify("wayland", "wayland-1", "ubuntu:GNOME"),
            SessionKind::WaylandGnomeKde
        );
        assert_eq!(
            classify("wayland", "wayland-1", "KDE"),
            SessionKind::WaylandGnomeKde
        );
        assert_eq!(
            classify("wayland", "wayland-1", "plasma"),
            SessionKind::WaylandGnomeKde
        );
    }

    #[test]
    fn unknown_wayland_is_other() {
        assert_eq!(
            classify("wayland", "wayland-1", "COSMIC"),
            SessionKind::WaylandOther
        );
        assert_eq!(classify("wayland", "wayland-1", ""), SessionKind::WaylandOther);
    }

    #[test]
    fn desktop_session_name_variants_are_recognized() {
        // `DESKTOP_SESSION`/`XDG_SESSION_DESKTOP` fallbacks use session names
        // (not the CURRENT_DESKTOP casing). Substring match must still catch
        // KDE/GNOME so they never fall through to `WaylandOther` (wtype-first).
        assert_eq!(
            classify("wayland", "wayland-1", "plasmawayland"),
            SessionKind::WaylandGnomeKde
        );
        assert_eq!(
            classify("wayland", "wayland-1", "plasma-wayland"),
            SessionKind::WaylandGnomeKde
        );
        assert_eq!(
            classify("wayland", "wayland-1", "gnome-wayland"),
            SessionKind::WaylandGnomeKde
        );
        assert_eq!(
            classify("wayland", "wayland-1", "gnome-xorg"),
            SessionKind::WaylandGnomeKde
        );
        // Merged form: CURRENT_DESKTOP empty, fallback provides the session.
        assert_eq!(
            classify("wayland", "wayland-1", ":gnome"),
            SessionKind::WaylandGnomeKde
        );
    }

    #[test]
    fn wayland_display_implies_wayland_unless_x11() {
        // Wayland socket present but session type unset (e.g. minimal launchers).
        assert_eq!(
            classify("", "wayland-1", "Hyprland"),
            SessionKind::WaylandHyprlandWlroots
        );
        // Explicit x11 wins (XWayland-only environments).
        assert_eq!(
            classify("x11", "wayland-1", "Hyprland"),
            SessionKind::X11
        );
    }

    #[test]
    fn case_and_whitespace_are_normalized() {
        assert_eq!(
            classify("  Wayland ", "wayland-1", "  HYPRLAND "),
            SessionKind::WaylandHyprlandWlroots
        );
        assert_eq!(
            classify("WAYLAND", "wayland-1", "Ubuntu:Gnome"),
            SessionKind::WaylandGnomeKde
        );
    }
}

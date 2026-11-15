use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::TrayIconBuilder;
use tauri::{Emitter, Manager};

/// Tray icon identifier (used to fetch the handle for live updates).
pub const TRAY_ID: &str = "voiceflow-tray";

/// Recording state mirrored onto the tray icon, so the bar/taskbar works as
/// a recording indicator (the primary surface on Wayland, a companion
/// surface everywhere else).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrayState {
    Idle,
    Recording,
    Transcribing,
    Done,
    Error,
}

/// Decode the embedded PNG icon (compile-time include).
fn base_icon() -> Option<tauri::image::Image<'static>> {
    let icon_bytes = include_bytes!("../icons/32x32.png");
    let img = image::load_from_memory(icon_bytes).ok()?;
    let rgba = img.to_rgba8();
    Some(tauri::image::Image::new_owned(
        rgba.into_raw(),
        img.width(),
        img.height(),
    ))
}

/// App icon with a status dot painted bottom-right. Generated at runtime so
/// no extra assets are needed.
fn badged_icon(r: u8, g: u8, b: u8) -> Option<tauri::image::Image<'static>> {
    let icon_bytes = include_bytes!("../icons/32x32.png");
    let mut img = image::load_from_memory(icon_bytes).ok()?.to_rgba8();
    let (w, h) = (img.width(), img.height());
    let radius = (w.min(h) as f32 * 0.22).max(3.0);
    let cx = w as f32 - radius - 1.0;
    let cy = h as f32 - radius - 1.0;
    for y in 0..h {
        for x in 0..w {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            if dx.mul_add(dx, dy * dy) <= radius * radius {
                img.put_pixel(x, y, image::Rgba([r, g, b, 255]));
            }
        }
    }
    let (w, h) = (img.width(), img.height());
    Some(tauri::image::Image::new_owned(img.into_raw(), w, h))
}

fn build_menu(
    app: &tauri::AppHandle,
    recording: bool,
) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    let settings = MenuItemBuilder::new("Settings").id("settings").build(app)?;
    let quit = MenuItemBuilder::new("Quit").id("quit").build(app)?;
    if recording {
        let stop = MenuItemBuilder::new("Stop recording")
            .id("stop")
            .build(app)?;
        MenuBuilder::new(app)
            .items(&[&stop, &settings, &quit])
            .build()
    } else {
        MenuBuilder::new(app).items(&[&settings, &quit]).build()
    }
}

/// Render a recording state onto the tray (icon, tooltip, menu). The timer
/// title is driven separately at 1 Hz while recording (see `set_title`);
/// it is cleared on every other state. All operations are best-effort.
pub fn set_state(app: &tauri::AppHandle, state: TrayState, detail: &str) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    let icon = match state {
        TrayState::Idle => base_icon(),
        TrayState::Recording | TrayState::Error => badged_icon(255, 69, 58),
        TrayState::Transcribing => badged_icon(10, 132, 255),
        TrayState::Done => badged_icon(52, 199, 89),
    };
    if let Some(icon) = icon {
        let _ = tray.set_icon(Some(icon));
    }
    let tooltip = match state {
        TrayState::Idle => "VoiceFlow".to_string(),
        TrayState::Recording => "VoiceFlow — recording…".to_string(),
        TrayState::Transcribing => "VoiceFlow — transcribing…".to_string(),
        TrayState::Done | TrayState::Error => {
            if detail.is_empty() {
                "VoiceFlow".to_string()
            } else {
                format!("VoiceFlow — {detail}")
            }
        }
    };
    let _ = tray.set_tooltip(Some(tooltip));
    if state != TrayState::Recording {
        let _ = tray.set_title(None as Option<String>);
    }
    let recording = matches!(state, TrayState::Recording | TrayState::Transcribing);
    if let Ok(menu) = build_menu(app, recording) {
        let _ = tray.set_menu(Some(menu));
    }
}

/// Set (or clear, with `None`) the tray title. Used for the `● MM:SS`
/// recording timer; best-effort.
pub fn set_title(app: &tauri::AppHandle, title: Option<&str>) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let _ = tray.set_title(title);
    }
}

pub fn setup_tray(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let menu = build_menu(app.handle(), false)?;
    let icon = base_icon().ok_or("Failed to decode tray icon")?;

    // On Wayland (Hyprland+Noctalia) the tray lives in Noctalia's
    // StatusNotifierWatcher layer, not in an X11 systray. Left-click
    // `show_menu_on_left_click` is X11-specific there and a no-op on
    // Noctalia (which opens the bar popup instead). Keep it on X11/Win
    // where the menu should open on left-click.
    let show_on_left = !crate::platform::is_linux_wayland();
    let _tray = TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .tooltip("VoiceFlow")
        .menu(&menu)
        .show_menu_on_left_click(show_on_left)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "quit" => {
                crate::graceful_shutdown(app);
            }
            "stop" => {
                crate::audio::request_stop_recording();
            }
            "settings" => {
                app.emit("open-settings", ()).ok();
                show_main_window(app);
            }
            _ => {}
        })
        .build(app)?;

    Ok(())
}

/// Show the Settings window.
///
/// On Wayland, `set_focus()`/`unminimize()` on a freshly-mapped window send
/// activation/`deiconify` requests that race the surface configure handshake
/// and get the client killed with a fatal Wayland protocol error (Error 71).
/// Those calls report `Ok` and die asynchronously at dispatch time, so the
/// failure can't be caught — the requests must not be sent at all. Hence:
/// a hidden window gets `show()` alone (the compositor focuses new maps on
/// its own), a minimized window gets `unminimize()` (safe: its surface is
/// already configured), and an already-visible window is left untouched.
/// Other platforms keep the legacy show + unminimize + focus sequence.
fn show_main_window(app: &tauri::AppHandle) {
    if let Some(main) = app.get_webview_window("main") {
        if crate::platform::is_linux_wayland() {
            if main.is_minimized().unwrap_or(false) {
                if let Err(e) = main.unminimize() {
                    tracing::warn!("tray: failed to unminimize main window: {}", e);
                }
            } else if !main.is_visible().unwrap_or(false) {
                if let Err(e) = main.show() {
                    tracing::warn!("tray: failed to show main window: {}", e);
                }
            }
        } else {
            if let Err(e) = main.show() {
                tracing::warn!("tray: failed to show main window: {}", e);
            }
            if let Err(e) = main.unminimize() {
                tracing::warn!("tray: failed to unminimize main window: {}", e);
            }
            if let Err(e) = main.set_focus() {
                tracing::warn!("tray: failed to focus main window: {}", e);
            }
        }
    }
}

pub fn show_already_running(app: &tauri::AppHandle) {
    show_main_window(app);
}

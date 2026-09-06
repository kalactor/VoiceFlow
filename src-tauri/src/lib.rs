use cpal::traits::{DeviceTrait, HostTrait};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{Emitter, Manager};

pub mod audio;
mod dictionary;
mod history;
mod injector;
mod logging;
mod models;
mod tray;

// ── Global recording guard ──────────────────────────────────────────
static IS_RECORDING: AtomicBool = AtomicBool::new(false);

// ── Settings serialization ─────────────────────────────────────────
// Serializes the entire set_settings operation (unregister → register → save)
// to prevent phantom shortcut handlers when concurrent saves race.
static SETTINGS_GUARD: std::sync::Mutex<()> = std::sync::Mutex::new(());

// ── Persistent overlay window ───────────────────────────────────────
// We create one overlay window and keep it alive for the app lifetime.
// When idle we move it off-screen; this avoids WebView2 render bugs
// triggered by repeated create/destroy cycles.
static OVERLAY_LABEL: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Compact overlay dimensions (logical pixels). The width leaves headroom
/// around the 44px pill so larger layouts (e.g. with the app icon enabled)
/// never clip at the window edge.
const OVERLAY_W: f64 = 200.0;
const OVERLAY_H: f64 = 44.0;
/// Off-screen parking spot for the idle overlay (logical pixels).
const OVERLAY_PARK_X: f64 = -10000.0;
const OVERLAY_PARK_Y: f64 = -10000.0;

/// User-dragged overlay position (logical pixels). Restored on each recording
/// instead of the default bottom-centre spot. Persisted across launches.
static CUSTOM_OVERLAY_POS: std::sync::Mutex<Option<(f64, f64)>> =
    std::sync::Mutex::new(None);
/// Timestamp of our last programmatic overlay move — used to tell our own
/// `set_position` calls apart from user drags in the `Moved` event handler.
static LAST_PROGRAMMATIC_MOVE: std::sync::Mutex<Option<std::time::Instant>> =
    std::sync::Mutex::new(None);
/// Last time the custom position was flushed to disk (throttles writes mid-drag).
static LAST_POS_SAVE: std::sync::Mutex<Option<std::time::Instant>> =
    std::sync::Mutex::new(None);

fn overlay_pos_path(app: &tauri::AppHandle) -> Option<std::path::PathBuf> {
    app.path()
        .app_data_dir()
        .ok()
        .map(|dir| dir.join("overlay_pos.json"))
}

fn load_custom_overlay_pos(app: &tauri::AppHandle) {
    let Some(path) = overlay_pos_path(app) else {
        return;
    };
    let Ok(contents) = std::fs::read_to_string(&path) else {
        return;
    };
    if let Ok([x, y]) = serde_json::from_str::<[f64; 2]>(&contents) {
        if let Ok(mut guard) = CUSTOM_OVERLAY_POS.lock() {
            *guard = Some((x, y));
        }
    }
}

/// Move the overlay without treating the resulting `Moved` event as a user drag.
fn set_overlay_position(overlay: &tauri::WebviewWindow, x: f64, y: f64) {
    if let Ok(mut guard) = LAST_PROGRAMMATIC_MOVE.lock() {
        *guard = Some(std::time::Instant::now());
    }
    if let Err(e) = overlay.set_position(tauri::LogicalPosition::new(x, y)) {
        tracing::warn!("overlay: failed to set position: {}", e);
    }
}

/// Check whether a logical-pixel point is visible on any connected monitor.
fn is_logical_point_visible(app: &tauri::AppHandle, x: f64, y: f64) -> bool {
    let Ok(monitors) = app.available_monitors() else {
        return false;
    };
    monitors.iter().any(|m| {
        let sf = m.scale_factor();
        if sf <= 0.0 {
            return false;
        }
        let pos = m.position();
        let size = m.size();
        let lx = f64::from(pos.x) / sf;
        let ly = f64::from(pos.y) / sf;
        let lw = f64::from(size.width) / sf;
        let lh = f64::from(size.height) / sf;
        x >= lx && x <= lx + lw && y >= ly && y <= ly + lh
    })
}

/// Record a user drag of the overlay (called from the `Moved` window event).
/// Our own programmatic moves and the off-screen parking spot are ignored.
fn handle_overlay_moved(
    app: &tauri::AppHandle,
    window: &tauri::Window,
    pos: &tauri::PhysicalPosition<i32>,
) {
    if let Ok(guard) = LAST_PROGRAMMATIC_MOVE.lock() {
        if let Some(t) = *guard {
            if t.elapsed() < std::time::Duration::from_secs(1) {
                return;
            }
        }
    }
    let sf = window.scale_factor().unwrap_or(1.0);
    if sf <= 0.0 {
        return;
    }
    let x = f64::from(pos.x) / sf;
    let y = f64::from(pos.y) / sf;
    if (x - OVERLAY_PARK_X).abs() < 1.0 && (y - OVERLAY_PARK_Y).abs() < 1.0 {
        return;
    }
    if let Ok(mut guard) = CUSTOM_OVERLAY_POS.lock() {
        *guard = Some((x, y));
    }
    // Throttle disk writes while dragging.
    let should_save = match LAST_POS_SAVE.lock() {
        Ok(mut guard) => {
            let save = guard.map_or(true, |t| {
                t.elapsed() > std::time::Duration::from_secs(1)
            });
            if save {
                *guard = Some(std::time::Instant::now());
            }
            save
        }
        Err(_) => false,
    };
    if should_save {
        if let Some(path) = overlay_pos_path(app) {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(&path, serde_json::json!([x, y]).to_string());
        }
    }
}

struct RecordingGuard;

impl RecordingGuard {
    fn acquire() -> Option<Self> {
        if IS_RECORDING.swap(true, Ordering::SeqCst) {
            None
        } else {
            // Reset the stop flag so record_audio doesn't immediately return
            // __STOPPED_EARLY__ from a stale signal left by a prior guard drop.
            audio::reset_stop_flag();
            Some(RecordingGuard)
        }
    }
}

impl Drop for RecordingGuard {
    fn drop(&mut self) {
        // Do NOT call request_stop_recording() here — record_audio already
        // sets STOP_RECORDING=true at the end of its control loop. Calling
        // it again here would leave the flag set for the NEXT recording,
        // causing it to instantly return __STOPPED_EARLY__.
        IS_RECORDING.store(false, Ordering::SeqCst);
    }
}

// ── Settings ────────────────────────────────────────────────────────
const CURRENT_SETTINGS_VERSION: u32 = 1;
const MIN_RECORDING_SECONDS: u32 = 5;
const MAX_RECORDING_SECONDS: u32 = 1800;
/// How long to keep the overlay visible after transcription completes (ms).
const OVERLAY_HIDE_DELAY_MS: u64 = 1200;
/// How long to keep the overlay visible when showing a recording error (ms).
const OVERLAY_ERROR_DELAY_MS: u64 = 1800;

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RecordingMode {
    Hold,
    Toggle,
}

impl Default for RecordingMode {
    fn default() -> Self {
        RecordingMode::Hold
    }
}

fn default_true() -> bool {
    true
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
#[serde(default)]
pub struct AppSettings {
    version: u32,
    model_size: String,
    language: String,
    auto_paste: bool,
    copy_only: bool,
    hotkey: String,
    max_recording_seconds: u32,
    microphone_id: String,
    auto_start: bool,
    theme: String,
    recording_mode: RecordingMode,
    /// Recording-pill elements (timer + waveform visible by default).
    /// `serde(default)` fills missing fields from the *type* default
    /// (`false`), so the `true` ones need explicit defaults for settings
    /// files written before these options existed.
    overlay_show_rec_dot: bool,
    #[serde(default = "default_true")]
    overlay_show_timer: bool,
    #[serde(default = "default_true")]
    overlay_show_waveform: bool,
    overlay_show_mic: bool,
    overlay_show_app_icon: bool,
}

#[cfg(target_os = "macos")]
const DEFAULT_HOTKEY: &str = "Cmd+Shift+F12";
#[cfg(not(target_os = "macos"))]
const DEFAULT_HOTKEY: &str = "Ctrl+Shift+F12";

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            version: CURRENT_SETTINGS_VERSION,
            model_size: "base".to_string(),
            language: "en".to_string(),
            auto_paste: true,
            copy_only: false,
            hotkey: DEFAULT_HOTKEY.to_string(),
            max_recording_seconds: 120,
            microphone_id: "".to_string(),
            auto_start: false,
            theme: "system".to_string(),
            recording_mode: RecordingMode::Hold,
            overlay_show_rec_dot: false,
            overlay_show_timer: true,
            overlay_show_waveform: true,
            overlay_show_mic: false,
            overlay_show_app_icon: false,
        }
    }
}

/// Apply forward migrations to a deserialized `AppSettings` and clamp
/// any numeric fields to their valid range.
fn migrate_settings(mut settings: AppSettings) -> AppSettings {
    // Future migration hooks, e.g.:
    //   if settings.version < 2 { /* rename or reshape fields */ }
    settings.version = CURRENT_SETTINGS_VERSION;
    settings.max_recording_seconds = settings
        .max_recording_seconds
        .clamp(MIN_RECORDING_SECONDS, MAX_RECORDING_SECONDS);
    if settings.theme.trim().is_empty() {
        settings.theme = "system".to_string();
    }
    // Ensure recording_mode is a valid value
    match settings.recording_mode {
        RecordingMode::Hold | RecordingMode::Toggle => {}
    }
    settings
}

struct ModelCache {
    model_path: std::path::PathBuf,
    ctx: whisper_rs::WhisperContext,
}

/// Build whisper context parameters with GPU acceleration when available.
/// Public so the `bench` example can load models with identical settings.
pub fn whisper_context_params() -> whisper_rs::WhisperContextParameters<'static> {
    let mut params = whisper_rs::WhisperContextParameters::default();
    // Enable GPU offload when compiled with cuda/metal features.
    params.use_gpu(true);
    // Flash-attention reduces memory bandwidth pressure on both CPU and GPU.
    params.flash_attn(true);
    params
}

fn settings_path(app: &tauri::AppHandle) -> Option<std::path::PathBuf> {
    app.path()
        .app_data_dir()
        .ok()
        .map(|dir| dir.join("settings.json"))
}

fn load_settings(app: &tauri::AppHandle) -> AppSettings {
    let Some(path) = settings_path(app) else {
        return AppSettings::default();
    };
    let Ok(contents) = std::fs::read_to_string(&path) else {
        return AppSettings::default();
    };
    match serde_json::from_str::<AppSettings>(&contents) {
        Ok(parsed) => migrate_settings(parsed),
        Err(e) => {
            tracing::warn!(
                path = %path.display(),
                "Settings file is corrupt or unreadable ({}). Using defaults.",
                e
            );
            AppSettings::default()
        }
    }
}

fn save_settings(app: &tauri::AppHandle, settings: &AppSettings) -> Result<(), String> {
    let path = settings_path(app).ok_or("Could not resolve settings path")?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create settings directory: {}", e))?;
    }
    let contents = serde_json::to_string_pretty(settings)
        .map_err(|e| format!("Failed to serialize settings: {}", e))?;
    std::fs::write(path, contents).map_err(|e| format!("Failed to save settings: {}", e))
}

// ── Tauri commands ──────────────────────────────────────────────────
#[tauri::command]
fn get_settings(state: tauri::State<std::sync::Mutex<AppSettings>>) -> AppSettings {
    state.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

#[tauri::command]
fn set_settings(
    app: tauri::AppHandle,
    state: tauri::State<std::sync::Mutex<AppSettings>>,
    settings: AppSettings,
) -> Result<(), String> {
    // Serialize the entire operation to prevent phantom shortcut handlers
    // when two concurrent set_settings calls race.
    let _guard = SETTINGS_GUARD.lock().unwrap_or_else(|p| p.into_inner());

    if !models::SUPPORTED_MODEL_SIZES.contains(&settings.model_size.as_str()) {
        return Err(format!(
            "Unsupported model size '{}'. Supported: {}",
            settings.model_size,
            models::SUPPORTED_MODEL_SIZES.join(", ")
        ));
    }
    // Validate language code to prevent panics in whisper_rs.
    const VALID_LANGUAGES: &[&str] = &[
        "auto", "en", "hi", "es", "fr", "de", "ja", "zh",
        "ar", "bg", "ca", "cs", "da", "nl", "fi", "el",
        "he", "hr", "hu", "id", "it", "ko", "ms", "nb",
        "pl", "pt", "ro", "ru", "sk", "sl", "sv", "th",
        "tr", "uk", "ur", "vi", "cy",
    ];
    if !VALID_LANGUAGES.contains(&settings.language.as_str()) {
        return Err(format!(
            "Unsupported language '{}'. Supported: {}",
            settings.language,
            VALID_LANGUAGES.join(", ")
        ));
    }
    let mut settings = migrate_settings(settings);
    // copy_only supersedes auto_paste — enforce mutual exclusivity so the
    // user can't end up in a confusing state where both are true.
    if settings.copy_only {
        settings.auto_paste = false;
    }
    let (old_hotkey, old_auto_start, old_mode) = {
        let s = state.lock().unwrap_or_else(|p| p.into_inner());
        (s.hotkey.clone(), s.auto_start, s.recording_mode.clone())
    };
    if old_hotkey != settings.hotkey || old_mode != settings.recording_mode {
        #[cfg(desktop)]
        {
            if !old_hotkey.trim().is_empty() {
                let _ = unregister_recording_shortcut(&app, &old_hotkey);
            }
            if let Err(e) = register_recording_shortcut(&app, &settings.hotkey) {
                let _ = register_recording_shortcut(&app, &old_hotkey);
                return Err(e);
            }
        }
    }
    if old_auto_start != settings.auto_start {
        use tauri_plugin_autostart::ManagerExt;
        // Skip the OS call when the entry is already in the desired state:
        // disabling a non-existent entry fails with "file not found" (os error 2).
        let needs_change = match app.autolaunch().is_enabled() {
            Ok(enabled) => enabled != settings.auto_start,
            // If the state can't be read, attempt the change (old behavior).
            Err(_) => true,
        };
        if needs_change {
            let res = if settings.auto_start {
                app.autolaunch().enable()
            } else {
                app.autolaunch().disable()
            };
            if let Err(e) = res {
                tracing::warn!("Failed to update autostart state: {}", e);
            }
        }
    }
    save_settings(&app, &settings)?;
    *state.lock().unwrap_or_else(|p| p.into_inner()) = settings;
    Ok(())
}

#[tauri::command]
fn stop_recording() {
    audio::request_stop_recording();
}

#[tauri::command]
fn cancel_download() {
    models::request_cancel_download();
}

#[tauri::command]
fn cancel_transcription() {
    audio::request_cancel_transcription();
}

#[derive(serde::Serialize)]
struct ModelStatus {
    model_size: String,
    filename: String,
    downloaded: bool,
    path: Option<String>,
    url: String,
    expected_size: Option<u64>,
}

#[tauri::command]
fn get_model_status(app: tauri::AppHandle) -> Vec<ModelStatus> {
    models::SUPPORTED_MODEL_SIZES
        .iter()
        .map(|size| {
            let path = models::find_model(&app, size);
            ModelStatus {
                model_size: (*size).to_string(),
                filename: models::model_filename(size),
                downloaded: path.is_some(),
                path: path.map(|p| p.display().to_string()),
                url: models::model_url(size),
                expected_size: models::expected_model_size(size),
            }
        })
        .collect()
}

#[tauri::command]
#[allow(non_snake_case)]
fn download_model(app: tauri::AppHandle, modelSize: String) -> Result<(), String> {
    let model_size = modelSize;
    tracing::info!("download_model command invoked for {}", model_size);

    // Validate and acquire the download lock synchronously so we can
    // return an immediate error if another download is in progress.
    // The actual download runs on a background thread so the command
    // returns immediately and the UI stays responsive.
    let app_clone = app.clone();
    let size = model_size.clone();

    std::thread::spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            models::download_model(&app_clone, &size)
        }));
        match result {
            Ok(Err(e)) => {
                tracing::error!("download_model background thread error for {}: {}", size, e);
                // Don't re-emit for cancellation — download_once / download_model
                // already emitted the event before returning Err.
                if e != "Download cancelled" {
                    app_clone
                        .emit(
                            "model-download-error",
                            serde_json::json!({ "model_size": size, "error": &e }),
                        )
                        .ok();
                }
            }
            Err(_) => {
                tracing::error!("download_model background thread panicked for {}", size);
                let msg = "Download crashed unexpectedly. Please try again.".to_string();
                app_clone
                    .emit(
                        "model-download-error",
                        serde_json::json!({ "model_size": size, "error": &msg }),
                    )
                    .ok();
            }
            Ok(Ok(_)) => {
                tracing::info!("download_model background thread completed for {}", size);
            }
        }
    });

    Ok(())
}

#[tauri::command]
fn unload_model(
    ctx_state: tauri::State<std::sync::Mutex<Option<ModelCache>>>,
) -> Result<String, String> {
    match ctx_state.try_lock() {
        Ok(mut cache) => {
            if cache.take().is_some() {
                Ok("Model unloaded from memory".to_string())
            } else {
                Ok("No model was loaded".to_string())
            }
        }
        Err(_) => Err("Cannot unload model while a transcription is in progress".to_string()),
    }
}

#[tauri::command]
fn preload_model(
    app: tauri::AppHandle,
    state: tauri::State<std::sync::Mutex<AppSettings>>,
    ctx_state: tauri::State<std::sync::Mutex<Option<ModelCache>>>,
) -> Result<String, String> {
    let settings = state.lock().unwrap_or_else(|p| p.into_inner()).clone();
    let model_path = models::find_model(&app, &settings.model_size)
        .ok_or_else(|| format!("Model '{}' not found. Download it first.", settings.model_size))?;

    let mut cache = match ctx_state.try_lock() {
        Ok(guard) => guard,
        Err(_) => return Err("Cannot preload model while a transcription is in progress".to_string()),
    };
    let already = cache.as_ref().map_or(false, |c| c.model_path == model_path);
    if already {
        return Ok("Model already loaded".to_string());
    }

    let ctx = whisper_rs::WhisperContext::new_with_params(
        &model_path.to_string_lossy(),
        whisper_context_params(),
    ).map_err(|e| format!("Failed to load model: {}", e))?;

    *cache = Some(ModelCache { model_path, ctx });
    Ok("Model preloaded successfully".to_string())
}

// ── Helpers ─────────────────────────────────────────────────────────
/// Show the overlay at the user's dragged position when one is saved and
/// still on-screen; otherwise fall back to the bottom-centre position on the
/// primary monitor (or the monitor the window is currently on).
fn position_overlay(app: &tauri::AppHandle, overlay: &tauri::WebviewWindow) {
    if let Ok(guard) = CUSTOM_OVERLAY_POS.lock() {
        if let Some((x, y)) = *guard {
            drop(guard);
            if is_logical_point_visible(app, x, y) {
                tracing::debug!(x, y, "overlay: restoring user position");
                set_overlay_position(overlay, x, y);
                return;
            }
            tracing::info!(x, y, "overlay: saved position is off-screen, using default");
        }
    }
    // Try the window's own monitor methods first, then fall back to the
    // app-level primary monitor lookup which doesn't depend on window position.
    let monitor = overlay
        .primary_monitor()
        .ok()
        .flatten()
        .or_else(|| overlay.current_monitor().ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else {
        // Last resort: hardcode a sensible position on the primary display.
        tracing::warn!("overlay: no monitor found, falling back to (500, 500)");
        set_overlay_position(overlay, 500.0, 500.0);
        return;
    };
    let sf = monitor.scale_factor();
    let phys = monitor.size();
    let lw = phys.width as f64 / sf;
    let lh = phys.height as f64 / sf;
    let x = ((lw - OVERLAY_W) / 2.0).max(0.0);
    let y = (lh - OVERLAY_H - 48.0).max(0.0);
    tracing::info!(x, y, lw, lh, sf, "overlay: positioning at ({}, {})", x, y);
    set_overlay_position(overlay, x, y);
}

/// Create the persistent overlay window (or return the existing one).
fn get_or_create_overlay(app: &tauri::AppHandle) -> Result<tauri::WebviewWindow, String> {
    if let Ok(guard) = OVERLAY_LABEL.lock() {
        if let Some(label) = guard.as_ref() {
            if let Some(win) = app.get_webview_window(label) {
                tracing::debug!("overlay: reused existing window '{}'", label);
                return Ok(win);
            }
            tracing::warn!("overlay: label set to '{}' but window not found, recreating", label);
        }
    }

    tracing::info!("overlay: creating new overlay window");
    let label = "voiceflow-overlay";
    let win = tauri::WebviewWindowBuilder::new(
        app,
        label,
        tauri::WebviewUrl::App("index.html?mode=overlay".into()),
    )
    .title("VoiceFlow Overlay")
    .inner_size(OVERLAY_W, OVERLAY_H)
    .transparent(true)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .shadow(false)
    .focused(false)
    .visible(false)
    // Fully transparent background (RGBA with alpha=0) so the WebView2
    // controller doesn't paint an opaque rectangle behind the content.
    .background_color(tauri::window::Color(0, 0, 0, 0))
    .build()
    .map_err(|e| format!("Failed to create overlay: {}", e))?;

    tracing::info!("overlay: window created, parking off-screen then showing");
    // Park off-screen before showing so the user never sees a creation flash.
    set_overlay_position(&win, OVERLAY_PARK_X, OVERLAY_PARK_Y);
    if let Err(e) = win.show() {
        tracing::error!("overlay: failed to show after creation: {}", e);
    }
    force_overlay_topmost(&win);

    if let Ok(mut guard) = OVERLAY_LABEL.lock() {
        *guard = Some(label.to_string());
    }

    Ok(win)
}

/// Move the overlay far off-screen (instead of hiding) to avoid the
/// WebView2 compositor bug triggered by hide/show cycles.
fn move_overlay_offscreen(overlay: &tauri::WebviewWindow) {
    tracing::debug!("overlay: moving off-screen");
    set_overlay_position(overlay, OVERLAY_PARK_X, OVERLAY_PARK_Y);
}

/// Force the overlay to be topmost on Windows using the raw SetWindowPos API.
/// This is a workaround for WebView2 sometimes losing its TOPMOST status after hide/show cycles.
///
/// # Safety
/// Uses FFI to call Win32 `SetWindowPos`. The HWND is obtained from Tauri's
/// window handle and is guaranteed valid for the lifetime of the window.
/// The function signature matches the Win32 API exactly per MSDN documentation.
#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
fn force_overlay_topmost(overlay: &tauri::WebviewWindow) {
    match overlay.hwnd() {
        Ok(hwnd) => {
            let h = hwnd.0;
            const HWND_TOPMOST: isize = -1;
            const SWP_NOSIZE: u32 = 0x0001;
            const SWP_NOMOVE: u32 = 0x0002;
            const SWP_NOACTIVATE: u32 = 0x0010;
            const SWP_SHOWWINDOW: u32 = 0x0040;

            extern "system" {
                fn SetWindowPos(
                    hWnd: *mut std::ffi::c_void,
                    hWndInsertAfter: *mut std::ffi::c_void,
                    x: i32,
                    y: i32,
                    cx: i32,
                    cy: i32,
                    u_flags: u32,
                ) -> i32;
            }

            // SAFETY: `h` is a valid HWND obtained from Tauri's window handle.
            // `HWND_TOPMOST` cast is the standard Win32 sentinel value.
            // All other parameters are zero/flags — no pointer aliasing risk.
            unsafe {
                let result = SetWindowPos(
                    h,
                    HWND_TOPMOST as *mut std::ffi::c_void,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                if result == 0 {
                    tracing::error!("overlay: SetWindowPos failed (returned 0)");
                } else {
                    tracing::debug!("overlay: SetWindowPos succeeded");
                }
            }
        }
        Err(e) => {
            tracing::error!("overlay: failed to get HWND for topmost: {}", e);
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn force_overlay_topmost(_overlay: &tauri::WebviewWindow) {}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct MicrophoneInfo {
    pub id: String,
    pub name: String,
}

#[tauri::command]
fn get_microphones() -> Result<Vec<MicrophoneInfo>, String> {
    let host = cpal::default_host();
    let devices = host
        .input_devices()
        .map_err(|e| format!("Failed to enumerate microphones: {}", e))?;

    let mut mics = Vec::new();
    for device in devices {
        if let Ok(name) = device.name() {
            mics.push(MicrophoneInfo {
                id: name.clone(),
                name,
            });
        }
    }
    // Sort alphabetically for a stable list
    mics.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(mics)
}

fn do_recording(app: tauri::AppHandle) {
    // Toggle mode: if already recording, stop instead of starting a new one.
    // Check happens INSIDE the guard failure path to avoid TOCTOU race.
    let _guard = match RecordingGuard::acquire() {
        Some(g) => g,
        None => {
            // Already recording — check if we should toggle-stop
            let state = app.state::<std::sync::Mutex<AppSettings>>();
            let settings = state.lock().unwrap_or_else(|p| p.into_inner()).clone();
            if settings.recording_mode == RecordingMode::Toggle {
                tracing::info!("toggle mode: stopping recording");
                audio::request_stop_recording();
            }
            return;
        }
    };
    tracing::info!("do_recording: starting");

    #[cfg(target_os = "windows")]
    {
        let state = app.state::<std::sync::Mutex<AppSettings>>();
        let settings = state.lock().unwrap_or_else(|p| p.into_inner()).clone();
        if settings.recording_mode == RecordingMode::Hold {
            spawn_shortcut_release_poller(settings.hotkey.clone());
        }
    }

    let app_clone = app.clone();
    std::thread::spawn(move || {
        let _guard = _guard;

        // ── Get or create the persistent overlay window ───────────────
        let overlay = match get_or_create_overlay(&app_clone) {
            Ok(w) => w,
            Err(e) => {
                tracing::error!("overlay: {}", e);
                return;
            }
        };

        // Ensure overlay is off-screen while we prime the React state.
        // This prevents a flash of stale content from the previous recording.
        set_overlay_position(&overlay, OVERLAY_PARK_X, OVERLAY_PARK_Y);

        // ── Resolve settings up front (needed for recording cap and event payload) ──
        let state = app_clone.state::<std::sync::Mutex<AppSettings>>();
        let settings = state.lock().unwrap_or_else(|p| p.into_inner()).clone();

        // Emit recording-started BEFORE showing the window so React transitions
        // to the "recording" state while the overlay is still invisible.
        // On first launch the listener may not be registered yet, so we also
        // re-emit after the delay as a safety net.
        // Include recording_mode so the overlay doesn't need a separate IPC call.
        let mode_str = match settings.recording_mode {
            RecordingMode::Hold => "hold",
            RecordingMode::Toggle => "toggle",
        };
        // Include recording_mode (so the overlay needs no extra IPC call) and
        // the pill layout (so the overlay renders the user's customization).
        let started_payload = serde_json::json!({
            "recording_mode": mode_str,
            "pill": {
                "dot": settings.overlay_show_rec_dot,
                "timer": settings.overlay_show_timer,
                "waveform": settings.overlay_show_waveform,
                "mic": settings.overlay_show_mic,
                "app_icon": settings.overlay_show_app_icon,
            },
        });
        app_clone.emit("recording-started", started_payload.clone()).ok();
        let _ = overlay.emit("recording-started", started_payload.clone());

        // Give WebView2 + React time to process the state change.
        tracing::info!("do_recording: waiting 200ms for overlay React to mount");
        std::thread::sleep(std::time::Duration::from_millis(200));

        // Re-emit in case the first emission was before React registered its listener.
        app_clone.emit("recording-started", started_payload.clone()).ok();
        let _ = overlay.emit("recording-started", started_payload.clone());

        // Now that React is in the correct state, move the overlay on-screen.
        tracing::info!("do_recording: positioning overlay on-screen");
        position_overlay(&app_clone, &overlay);
        if let Err(e) = overlay.show() {
            tracing::error!("overlay: failed to show: {}", e);
        }
        if let Err(e) = overlay.set_skip_taskbar(true) {
            tracing::warn!("overlay: failed to set skip-taskbar: {}", e);
        }
        force_overlay_topmost(&overlay);
        tracing::info!("do_recording: overlay shown");
        tray::set_state(&app_clone, tray::TrayState::Recording, "");

        // ── Record ──
        let mic_id = if settings.microphone_id.is_empty() {
            None
        } else {
            Some(settings.microphone_id.as_str())
        };
        let (audio_data, sample_rate) =
            match audio::record_audio(&app_clone, settings.max_recording_seconds, mic_id) {
                Ok(v) => v,
                Err(e) if e == "__STOPPED_EARLY__" => {
                    // User released key before recording started (quick tap).
                    // Park off-screen after a brief moment so it doesn't flash.
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    move_overlay_offscreen(&overlay);
                    tray::set_state(&app_clone, tray::TrayState::Idle, "");
                    return;
                }
                Err(e) => {
                    tray::set_state(&app_clone, tray::TrayState::Error, &e);
                    app_clone.emit("recording-error", e).ok();
                    // Linger so the overlay's error state is perceptible.
                    std::thread::sleep(std::time::Duration::from_millis(OVERLAY_ERROR_DELAY_MS));
                    move_overlay_offscreen(&overlay);
                    tray::set_state(&app_clone, tray::TrayState::Idle, "");
                    return;
                }
            };

        app_clone.emit("recording-finished", ()).ok();
        let _ = overlay.emit("recording-finished", ());
        tray::set_state(&app_clone, tray::TrayState::Transcribing, "");

        let model_path = match models::find_model(&app_clone, &settings.model_size) {
            Some(p) => p,
            None => {
                let msg = format!(
                    "Model '{}' not found. Please download it from Settings.",
                    settings.model_size
                );
                tray::set_state(&app_clone, tray::TrayState::Error, &msg);
                app_clone.emit("recording-error", msg).ok();
                // Linger so the overlay's error state is perceptible.
                std::thread::sleep(std::time::Duration::from_millis(OVERLAY_ERROR_DELAY_MS));
                move_overlay_offscreen(&overlay);
                tray::set_state(&app_clone, tray::TrayState::Idle, "");
                return;
            }
        };

        // ── Transcribe (cached WhisperContext – reload only when model changes) ──
        let ctx_state = app_clone.state::<std::sync::Mutex<Option<ModelCache>>>();
        let transcription_result: Result<audio::TranscriptionResult, String> = {
            let mut cache = ctx_state.lock().unwrap_or_else(|p| p.into_inner());
            let needs_reload = cache.as_ref().map_or(true, |c| c.model_path != model_path);
            if needs_reload {
                match whisper_rs::WhisperContext::new_with_params(
                    &model_path.to_string_lossy(),
                    whisper_context_params(),
                ) {
                    Ok(ctx) => {
                        *cache = Some(ModelCache { model_path: model_path.clone(), ctx });
                    }
                    Err(e) => {
                        let msg = format!("Failed to load model: {e}");
                        tray::set_state(&app_clone, tray::TrayState::Error, &msg);
                        app_clone.emit("recording-error", msg).ok();
                        // Linger so the overlay's error state is perceptible.
                        std::thread::sleep(std::time::Duration::from_millis(OVERLAY_ERROR_DELAY_MS));
                        move_overlay_offscreen(&overlay);
                        tray::set_state(&app_clone, tray::TrayState::Idle, "");
                        return;
                    }
                }
            }
            match cache.as_ref() {
                Some(c) => audio::transcribe_with_ctx(&audio_data, sample_rate, &c.ctx, &settings.language),
                None => Err("Model cache is empty".to_string()),
            }
        };
        let transcription = match transcription_result {
            Ok(result) => result,
            Err(e) => {
                tray::set_state(&app_clone, tray::TrayState::Error, &e);
                app_clone.emit("recording-error", e).ok();
                // Linger so the overlay's error state is perceptible.
                std::thread::sleep(std::time::Duration::from_millis(OVERLAY_ERROR_DELAY_MS));
                move_overlay_offscreen(&overlay);
                tray::set_state(&app_clone, tray::TrayState::Idle, "");
                return;
            }
        };

        // Apply dictionary replacements BEFORE saving to history and emitting
        // events so that the corrected text is consistent everywhere.
        let final_text = dictionary::apply_dictionary_from_app(&app_clone, &transcription.text);

        let _ = history::append_entry(&app_clone, &final_text, transcription.duration_seconds);

        injector::inject_text(&final_text, settings.auto_paste, settings.copy_only);
        let word_count = final_text
            .split_whitespace()
            .filter(|w| !w.is_empty())
            .count() as u32;
        tray::set_state(
            &app_clone,
            tray::TrayState::Done,
            &format!(
                "{} {} in {:.1}s",
                word_count,
                if word_count == 1 { "word" } else { "words" },
                transcription.duration_seconds,
            ),
        );
        app_clone
            .emit(
                "transcription-done",
                serde_json::json!({
                    "text": &final_text,
                    "duration_seconds": transcription.duration_seconds,
                    "word_count": word_count,
                }),
            )
            .ok();
        let _ = overlay.emit(
            "transcription-done",
            serde_json::json!({
                "text": &final_text,
                "duration_seconds": transcription.duration_seconds,
                "word_count": word_count,
            }),
        );

        // Keep overlay visible briefly so the transcribing UI + stats are perceptible
        std::thread::sleep(std::time::Duration::from_millis(OVERLAY_HIDE_DELAY_MS));
        move_overlay_offscreen(&overlay);
        tray::set_state(&app_clone, tray::TrayState::Idle, "");
    });
}

#[cfg(desktop)]
fn register_recording_shortcut(app: &tauri::AppHandle, hotkey: &str) -> Result<(), String> {
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

    let shortcut: tauri_plugin_global_shortcut::Shortcut = hotkey
        .parse()
        .map_err(|e| format!("Invalid shortcut '{}': {}", hotkey, e))?;
    let handle = app.clone();
    let handle_for_release = app.clone();
    app.global_shortcut()
        .on_shortcut(shortcut, move |_app, _shortcut, event| match event.state {
            ShortcutState::Pressed => do_recording(handle.clone()),
            ShortcutState::Released => {
                // In toggle mode, the user presses the shortcut again to stop —
                // release events are ignored.
                let state = handle_for_release.state::<std::sync::Mutex<AppSettings>>();
                let mode = state.lock().unwrap_or_else(|p| p.into_inner()).recording_mode.clone();
                if mode == RecordingMode::Hold {
                    audio::request_stop_recording();
                }
            }
        })
        .map_err(|e| format!("Failed to register shortcut '{}': {}", hotkey, e))
}

#[cfg(desktop)]
fn unregister_recording_shortcut(app: &tauri::AppHandle, hotkey: &str) -> Result<(), String> {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;

    let shortcut: tauri_plugin_global_shortcut::Shortcut = hotkey
        .parse()
        .map_err(|e| format!("Invalid shortcut '{}': {}", hotkey, e))?;
    app.global_shortcut()
        .unregister(shortcut)
        .map_err(|e| format!("Failed to unregister shortcut '{}': {}", hotkey, e))
}

// ── Windows shortcut release detection ────────────────────────────
// Windows RegisterHotKey does not deliver release events for multi-key
// shortcuts, so we poll the main key via GetAsyncKeyState ourselves.

#[cfg(target_os = "windows")]
fn key_name_to_vk(name: &str) -> Option<i16> {
    match name {
        // Function keys
        "F1" => Some(0x70),
        "F2" => Some(0x71),
        "F3" => Some(0x72),
        "F4" => Some(0x73),
        "F5" => Some(0x74),
        "F6" => Some(0x75),
        "F7" => Some(0x76),
        "F8" => Some(0x77),
        "F9" => Some(0x78),
        "F10" => Some(0x79),
        "F11" => Some(0x7A),
        "F12" => Some(0x7B),
        "F13" => Some(0x7C),
        "F14" => Some(0x7D),
        "F15" => Some(0x7E),
        "F16" => Some(0x7F),
        "F17" => Some(0x80),
        "F18" => Some(0x81),
        "F19" => Some(0x82),
        "F20" => Some(0x83),
        "F21" => Some(0x84),
        "F22" => Some(0x85),
        "F23" => Some(0x86),
        "F24" => Some(0x87),
        // Letters
        "A" => Some(0x41),
        "B" => Some(0x42),
        "C" => Some(0x43),
        "D" => Some(0x44),
        "E" => Some(0x45),
        "F" => Some(0x46),
        "G" => Some(0x47),
        "H" => Some(0x48),
        "I" => Some(0x49),
        "J" => Some(0x4A),
        "K" => Some(0x4B),
        "L" => Some(0x4C),
        "M" => Some(0x4D),
        "N" => Some(0x4E),
        "O" => Some(0x4F),
        "P" => Some(0x50),
        "Q" => Some(0x51),
        "R" => Some(0x52),
        "S" => Some(0x53),
        "T" => Some(0x54),
        "U" => Some(0x55),
        "V" => Some(0x56),
        "W" => Some(0x57),
        "X" => Some(0x58),
        "Y" => Some(0x59),
        "Z" => Some(0x5A),
        // Digits
        "0" => Some(0x30),
        "1" => Some(0x31),
        "2" => Some(0x32),
        "3" => Some(0x33),
        "4" => Some(0x34),
        "5" => Some(0x35),
        "6" => Some(0x36),
        "7" => Some(0x37),
        "8" => Some(0x38),
        "9" => Some(0x39),
        // Numpad
        "Numpad0" => Some(0x60),
        "Numpad1" => Some(0x61),
        "Numpad2" => Some(0x62),
        "Numpad3" => Some(0x63),
        "Numpad4" => Some(0x64),
        "Numpad5" => Some(0x65),
        "Numpad6" => Some(0x66),
        "Numpad7" => Some(0x67),
        "Numpad8" => Some(0x68),
        "Numpad9" => Some(0x69),
        // Special keys
        "Space" => Some(0x20),
        "Enter" | "Return" => Some(0x0D),
        "Escape" | "Esc" => Some(0x1B),
        "Tab" => Some(0x09),
        "Backspace" => Some(0x08),
        "Delete" | "Del" => Some(0x2E),
        "Insert" | "Ins" => Some(0x2D),
        "Home" => Some(0x24),
        "End" => Some(0x23),
        "PageUp" => Some(0x21),
        "PageDown" => Some(0x22),
        "Up" => Some(0x26),
        "Down" => Some(0x28),
        "Left" => Some(0x25),
        "Right" => Some(0x27),
        // Punctuation / symbols
        "Plus" | "Equal" | "=" => Some(0xBB),
        "Minus" | "-" => Some(0xBD),
        "Comma" | "," => Some(0xBC),
        "Period" | "." => Some(0xBE),
        "Slash" | "/" => Some(0xBF),
        "Semicolon" | ";" => Some(0xBA),
        "Quote" | "'" | "\"" => Some(0xDE),
        "Backslash" | "\\" => Some(0xDC),
        "BracketLeft" | "[" => Some(0xDB),
        "BracketRight" | "]" => Some(0xDD),
        "Backquote" | "`" | "~" => Some(0xC0),
        _ => None,
    }
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
fn spawn_shortcut_release_poller(hotkey: String) {
    extern "system" {
        fn GetAsyncKeyState(vKey: i32) -> i16;
    }

    let main_key = hotkey.split('+').last().unwrap_or("").trim().to_string();
    let Some(vk) = key_name_to_vk(&main_key) else {
        tracing::debug!(hotkey = %hotkey, "No VK mapping for shortcut key; skipping release poll");
        return;
    };

    std::thread::spawn(move || {
        // Wait briefly so the OS key state reflects the press.
        std::thread::sleep(std::time::Duration::from_millis(150));

        // Safety: stop polling after 30 seconds to avoid leaking threads
        // if the key never registers as released (e.g. hardware issue).
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);

        loop {
            if std::time::Instant::now() >= deadline {
                tracing::warn!(
                    "Shortcut release poller timed out after 30s for key {}",
                    main_key
                );
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
            let state = unsafe { GetAsyncKeyState(i32::from(vk)) };
            if state >= 0 {
                // High bit (bit 15) not set => key is not currently pressed.
                tracing::debug!("Shortcut key released; requesting stop");
                audio::request_stop_recording();
                break;
            }
        }
    });
}

// ── Graceful shutdown ───────────────────────────────────────────────
pub fn graceful_shutdown(app: &tauri::AppHandle) {
    // Signal any in-flight recording to stop.
    audio::request_stop_recording();

    // Wait up to 2 seconds for the recording thread to wind down.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while IS_RECORDING.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    // Release the OS-level global shortcut handle.
    #[cfg(desktop)]
    {
        let state = app.state::<std::sync::Mutex<AppSettings>>();
        let hotkey = state.lock().unwrap_or_else(|p| p.into_inner()).hotkey.clone();
        if !hotkey.trim().is_empty() {
            let _ = unregister_recording_shortcut(app, &hotkey);
        }
    }

    app.exit(0);
}

// ── App entry ───────────────────────────────────────────────────────
pub fn run() {
    // Keep the WorkerGuard alive for the entire process lifetime so the
    // non-blocking file appender's flush thread stays running.
    let _log_guard = logging::init();
    tracing::info!("VoiceFlow starting");

    match tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tray::show_already_running(app);
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None))
        .manage(std::sync::Mutex::new(AppSettings::default()))
        .manage(std::sync::Mutex::new(Option::<ModelCache>::None))
        .invoke_handler(tauri::generate_handler![
            get_settings,
            set_settings,
            stop_recording,
            cancel_download,
            cancel_transcription,
            get_model_status,
            download_model,
            preload_model,
            unload_model,
            history::get_history_stats,
            history::get_history_entries,
            history::delete_history_entry,
            history::clear_history,
            history::export_history_txt,
            history::export_history_csv,
            dictionary::get_dictionary,
            dictionary::add_dictionary_entry,
            dictionary::remove_dictionary_entry,
            dictionary::update_dictionary_entry,
            get_microphones,
        ])
        .on_window_event(|window, event| {
            // Persist user drags of the recording overlay so its position
            // survives across recordings and restarts.
            if let tauri::WindowEvent::Moved(pos) = event {
                if window.label() == "voiceflow-overlay" {
                    handle_overlay_moved(window.app_handle(), window, pos);
                }
                return;
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                // Never hide the overlay — it's moved off-screen instead.
                if window.label() == "voiceflow-overlay" {
                    api.prevent_close();
                    return;
                }
                api.prevent_close();
                if let Err(e) = window.hide() {
                    tracing::warn!("{}: failed to hide on close request: {}", window.label(), e);
                }
            }
        })
        .setup(|app| {
            let app_handle = app.handle().clone();
            let loaded_settings = load_settings(&app_handle);
            load_custom_overlay_pos(&app_handle);
            let loaded_hotkey = loaded_settings.hotkey.clone();
            let state = app.state::<std::sync::Mutex<AppSettings>>();
            *state.lock().unwrap_or_else(|p| p.into_inner()) = loaded_settings.clone();

            {
                use tauri_plugin_autostart::ManagerExt;
                // Skip the OS call when the entry is already in the desired state:
                // disabling a non-existent entry fails with "file not found" (os error 2).
                let needs_change = match app.autolaunch().is_enabled() {
                    Ok(enabled) => enabled != loaded_settings.auto_start,
                    // If the state can't be read, attempt the change (old behavior).
                    Err(_) => true,
                };
                if needs_change {
                    let res = if loaded_settings.auto_start {
                        app.autolaunch().enable()
                    } else {
                        app.autolaunch().disable()
                    };
                    if let Err(e) = res {
                        tracing::warn!("Failed to apply autostart state: {}", e);
                    }
                }
            }

            models::cleanup_stale_downloads(&app_handle);
            if let Err(e) = tray::setup_tray(app) {
                tracing::error!("Fatal: failed to set up system tray: {}", e);
                return Err(e);
            }

            // ── Register global shortcut ────────────────────────────
            // Non-fatal: if registration fails entirely, the app still launches
            // so the user can pick a different hotkey from Settings.
            #[cfg(desktop)]
            if let Err(e) = register_recording_shortcut(&app_handle, &loaded_hotkey) {
                tracing::warn!(
                    hotkey = %loaded_hotkey,
                    "Could not register configured shortcut: {}", e
                );
                let fallback_hotkey = AppSettings::default().hotkey;
                if let Err(e2) = register_recording_shortcut(&app_handle, &fallback_hotkey) {
                    tracing::warn!(
                        hotkey = %fallback_hotkey,
                        "Could not register fallback shortcut: {}. Open Settings to choose a different hotkey.",
                        e2
                    );
                } else {
                    // Fallback succeeded — persist the fallback hotkey so settings
                    // reflect the actually-active shortcut.
                    let state = app.state::<std::sync::Mutex<AppSettings>>();
                    let mut s = state.lock().unwrap_or_else(|p| p.into_inner());
                    s.hotkey = fallback_hotkey;
                    let _ = save_settings(&app_handle, &s);
                }
            }

            // ── Auto-download base model on first launch ────────────
            {
                let h = app.handle().clone();
                std::thread::spawn(move || {
                    if models::find_model(&h, "base").is_none() {
                        if let Some(main_win) = h.get_webview_window("main") {
                            if let Err(e) = main_win.show() {
                                tracing::warn!("auto-download: failed to show main window: {}", e);
                            }
                        }
                        // Retry up to 3 times with increasing backoff.
                        let mut auto_download_succeeded = false;
                        for attempt in 1..=3u32 {
                            tracing::info!(
                                "auto-download: attempt {}/3 for base model",
                                attempt
                            );
                            match models::download_model(&h, "base") {
                                Ok(_) => {
                                    tracing::info!("auto-download: base model downloaded successfully");
                                    auto_download_succeeded = true;
                                    break;
                                }
                                Err(e) => {
                                    tracing::warn!(
                                        "auto-download: attempt {}/3 failed: {}",
                                        attempt,
                                        e
                                    );
                                    if attempt < 3 {
                                        std::thread::sleep(std::time::Duration::from_secs(
                                            attempt as u64 * 5,
                                        ));
                                    }
                                }
                            }
                        }
                        if !auto_download_succeeded {
                            tracing::error!("Auto-download of base model failed after 3 attempts");
                            h.emit(
                                "model-download-error",
                                serde_json::json!({
                                    "model_size": "base",
                                    "error": "Auto-download of base model failed after 3 attempts. Please download it manually from Settings."
                                }),
                            )
                            .ok();
                        }
                    }
                });
            }

            Ok(())
        })
        .run(tauri::generate_context!())
    {
        Ok(()) => {}
        Err(e) => {
            tracing::error!("Fatal Tauri runtime error: {}", e);
            std::process::exit(1);
        }
    }
}

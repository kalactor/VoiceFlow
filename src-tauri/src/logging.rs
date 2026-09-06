//! Structured logging setup for VoiceFlow.
//!
//! Initializes a `tracing` subscriber that writes to **both**:
//!   1. stderr — for live developer feedback during `cargo run`.
//!   2. a daily-rotated file under `<app data dir>/logs/voiceflow.log.<date>`.
//!
//! A panic hook is also installed so that unwinding panics are captured into
//! the log file before the process exits — critical for diagnosing bug
//! reports without asking the user to re-run with stderr attached.
//!
//! The returned [`WorkerGuard`] must be kept alive for the lifetime of the
//! app so the non-blocking file writer's background thread can flush.

use std::path::PathBuf;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::{fmt, prelude::*, EnvFilter};

/// Application identifier — must match `tauri.conf.json::identifier`.
const APP_ID: &str = "com.voiceflow.app";

/// Resolve the per-user log directory for the running OS.
fn resolve_log_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA")
            .map(|appdata| PathBuf::from(appdata).join(APP_ID).join("logs"))
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").map(|home| {
            PathBuf::from(home)
                .join("Library/Application Support")
                .join(APP_ID)
                .join("logs")
        })
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
            .map(|base| base.join(APP_ID).join("logs"))
    }
}

/// Install the global tracing subscriber.
///
/// Returns a `WorkerGuard` that must be kept alive (e.g. stored in a local
/// inside `main()` or `run()`) so the file writer's background flush thread
/// stays alive until process exit. If the log directory cannot be resolved
/// or created, file logging is skipped silently and only stderr is used.
pub fn init() -> Option<WorkerGuard> {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,voiceflow_tauri_lib=debug"));

    let stderr_layer = fmt::layer()
        .with_target(false)
        .with_writer(std::io::stderr);

    let (file_layer, guard) = match resolve_log_dir() {
        Some(dir) => match std::fs::create_dir_all(&dir) {
            Ok(()) => {
                let file_appender = tracing_appender::rolling::daily(&dir, "voiceflow.log");
                let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);
                let layer = fmt::layer()
                    .with_ansi(false)
                    .with_target(true)
                    .with_writer(non_blocking);
                (Some(layer), Some(guard))
            }
            Err(e) => {
                // The tracing subscriber isn't installed yet, so write
                // directly to stderr — this is the only audible signal that
                // file logging has been disabled.
                eprintln!(
                    "logging: failed to create log directory {}: {} (file logs disabled)",
                    dir.display(),
                    e
                );
                (None, None)
            }
        },
        None => (None, None),
    };

    tracing_subscriber::registry()
        .with(filter)
        .with(stderr_layer)
        .with(file_layer)
        .init();

    install_panic_hook();
    guard
}

/// Forward panics through `tracing::error!` so they end up in the log file.
fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "<unknown>".to_string());
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "<non-string panic payload>".to_string());

        tracing::error!(target: "panic", location = %location, payload = %payload, "panic");
        default_hook(info);
    }));
}

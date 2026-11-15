use arboard::Clipboard;
use enigo::{Direction, Enigo, Key, Keyboard, Settings};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::platform::SessionKind;

// macOS uses Cmd (Meta) for paste; Windows/Linux use Ctrl.
#[cfg(target_os = "macos")]
const PASTE_MODIFIER: Key = Key::Meta;
#[cfg(not(target_os = "macos"))]
const PASTE_MODIFIER: Key = Key::Control;

/// Maximum number of paste retry attempts.
const MAX_PASTE_RETRIES: u32 = 3;

/// Delay between paste retry attempts.
const PASTE_RETRY_DELAY_MS: u64 = 200;

/// Paste methods selectable via Settings → General → Output.
/// `auto` picks the chain from the detected session; the rest pin one
/// backend (useful for testing individual rungs of the fallback chain).
pub const PASTE_BACKENDS: &[&str] = &["auto", "wtype", "dotool", "ydotool", "clipboard"];

/// A concrete Ctrl+V keypress backend. The clipboard set/restore logic
/// around these is shared — only the keypress itself differs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PasteBackend {
    Wtype,
    Dotool,
    Ydotool,
    Enigo,
}

impl PasteBackend {
    fn name(self) -> &'static str {
        match self {
            PasteBackend::Wtype => "wtype",
            PasteBackend::Dotool => "dotool",
            PasteBackend::Ydotool => "ydotool",
            PasteBackend::Enigo => "enigo",
        }
    }
}

/// Ordered candidate backends for a session + user preference.
/// Pure function (no process spawning) so the fallback order is unit-testable.
///
/// - `auto` on X11 → the legacy enigo path, unchanged.
/// - `auto` on Hyprland/wlroots (or unknown Wayland) →
///   `wtype` → `dotool` → `ydotool`.
/// - `auto` on GNOME/KDE Wayland → `dotool` → `ydotool`
///   (`wtype` needs the virtual-keyboard protocol those compositors lack,
///   so it is never tried first there).
/// - Explicit preferences pin a single backend; `clipboard`/unknown fall
///   back to `auto` (the caller folds `clipboard` into copy-only first).
fn resolve_chain(session: SessionKind, preference: &str) -> Vec<PasteBackend> {
    match preference {
        "wtype" => vec![PasteBackend::Wtype],
        "dotool" => vec![PasteBackend::Dotool],
        "ydotool" => vec![PasteBackend::Ydotool],
        _ => match session {
            SessionKind::X11 => vec![PasteBackend::Enigo],
            SessionKind::WaylandHyprlandWlroots | SessionKind::WaylandOther => {
                vec![PasteBackend::Wtype, PasteBackend::Dotool, PasteBackend::Ydotool]
            }
            SessionKind::WaylandGnomeKde => vec![PasteBackend::Dotool, PasteBackend::Ydotool],
        },
    }
}

/// The exact command line for a backend: (binary, args, optional stdin).
/// Pure mapping, unit-tested; keep in sync with upstream docs:
///
/// - `wtype -M ctrl v -m ctrl` (atx/wtype README: "Press Ctrl+C" example).
/// - `echo "key ctrl+v" | dotool` (dotool man page: actions from stdin,
///   `key CHORD` with `ctrl` modifier).
/// - `ydotool key 29:1 47:1 47:0 29:0` (ydotool v1 `key` takes raw keycodes
///   `<code>:<1 press|0 release>`; 29 is `KEY_LEFTCTRL` and 47 is `KEY_V` per
///   `linux/input-event-codes.h`). Requires the `ydotoold` daemon.
///
/// Returns `None` for `Enigo`, which runs in-process rather than via shell.
type BackendCommand = Option<(&'static str, Vec<String>, Option<Vec<u8>>)>;

fn backend_command(backend: PasteBackend) -> BackendCommand {
    match backend {
        PasteBackend::Wtype => Some((
            "wtype",
            vec!["-M".to_string(), "ctrl".to_string(), "v".to_string(), "-m".to_string(), "ctrl".to_string()],
            None,
        )),
        PasteBackend::Dotool => Some(("dotool", Vec::new(), Some(b"key ctrl+v\n".to_vec()))),
        PasteBackend::Ydotool => Some((
            "ydotool",
            vec!["key".to_string(), "29:1".to_string(), "47:1".to_string(), "47:0".to_string(), "29:0".to_string()],
            None,
        )),
        PasteBackend::Enigo => None,
    }
}

/// Find an executable on `PATH` without new dependencies.
/// On Unix also requires the executable bit (a stray non-executable
/// `wtype` text file must not shadow the real binary check).
fn find_on_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let candidate = dir.join(name);
        if !candidate.is_file() {
            continue;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let Ok(meta) = std::fs::metadata(&candidate) else {
                continue;
            };
            if meta.permissions().mode() & 0o111 == 0 {
                continue;
            }
        }
        return Some(candidate);
    }
    None
}

/// Run one backend's Ctrl+V keypress. `Ok` = exit code 0.
///
/// An exit-code-0 is trusted as success (no cross-backend retry): every
/// backend in the chain fails fast and loud when it cannot work —
/// missing compositor protocol, no daemon, no `input`-group permission —
/// and retrying a *different* backend after a reported success could
/// double-paste into the target app.
fn try_backend(backend: PasteBackend) -> Result<(), String> {
    let Some((exe, args, stdin_bytes)) = backend_command(backend) else {
        return Err(format!("{} runs in-process, not via shell", backend.name()));
    };
    let path = find_on_path(exe).ok_or_else(|| format!("{exe} not found on PATH"))?;
    tracing::debug!(backend = backend.name(), "paste: attempting");
    let mut child = Command::new(&path)
        .args(&args)
        .stdin(if stdin_bytes.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to spawn {exe}: {e}"))?;
    if let Some(input) = stdin_bytes {
        // 11 bytes into a 64 KiB pipe buffer: cannot block.
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(&input);
        }
        // `stdin` dropped here → EOF → the tool runs and exits.
    }
    let output = child
        .wait_with_output()
        .map_err(|e| format!("failed waiting for {exe}: {e}"))?;
    if output.status.success() {
        tracing::debug!(backend = backend.name(), "paste: succeeded");
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        if detail.is_empty() {
            Err(format!("{exe} exited with {}", output.status))
        } else {
            Err(format!("{exe} exited with {}: {detail}", output.status))
        }
    }
}

/// What happened to the transcript. The caller (lib.rs) uses this to decide
/// whether to surface a notice: transcription itself always succeeded.
#[derive(Debug, PartialEq, Eq)]
pub enum PasteOutcome {
    /// Ctrl+V was injected via the named backend.
    Pasted { backend: &'static str },
    /// Transcript is on the clipboard by request (copy-only mode,
    /// auto-paste off, or "Clipboard only" method) — nothing to report.
    ClipboardOnly,
    /// Every backend failed; the transcript was LEFT on the clipboard so
    /// the user can paste manually. The reason is user-facing.
    Degraded { reason: String },
    /// The clipboard itself was unreachable (nothing was pasted or copied).
    NoClipboard(String),
}

pub fn inject_text(
    text: &str,
    auto_paste: bool,
    copy_only: bool,
    paste_preference: &str,
    session: SessionKind,
) -> PasteOutcome {
    let mut clipboard = match Clipboard::new() {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!("Failed to access clipboard: {}", e);
            return PasteOutcome::NoClipboard(format!("Failed to access clipboard: {e}"));
        }
    };

    let previous = clipboard.get_text().ok();

    if let Err(e) = clipboard.set_text(text) {
        tracing::warn!("Failed to set clipboard text: {}", e);
        return PasteOutcome::NoClipboard(format!("Failed to set clipboard text: {e}"));
    }
    // Wayland clipboard (wl_data_control / ext-data-control) is asynchronous:
    // give the compositor a moment to take ownership before we synthesize
    // Ctrl+V, otherwise the target app pastes stale content or nothing.
    // Cheap on every platform (X11/Win need ≤1 ms anyway).
    std::thread::sleep(std::time::Duration::from_millis(80));

    // "Clipboard only" method behaves exactly like copy_only for this run:
    // transcript stays on the clipboard, no keypress attempted.
    // Clipboard restore runs on a detached thread so we don't block the caller
    // (which holds the RecordingGuard and would prevent new recordings for 30 s).
    if copy_only || paste_preference == "clipboard" {
        tracing::debug!("copy_only mode: transcript placed on clipboard");
        if let Some(prev) = previous {
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(30));
                match Clipboard::new() {
                    Ok(mut cb) => {
                        if let Err(e) = cb.set_text(prev) {
                            tracing::warn!("Failed to restore previous clipboard content: {}", e);
                        }
                    }
                    Err(e) => {
                        tracing::warn!("Failed to open clipboard for restore: {}", e);
                    }
                }
            });
        }
        return PasteOutcome::ClipboardOnly;
    }

    if !auto_paste {
        // Neither auto_paste nor copy_only — restore the original clipboard content.
        // The transcript was set on the clipboard but never pasted, so restore it.
        if let Some(prev) = previous {
            if let Err(e) = clipboard.set_text(prev) {
                tracing::warn!("Failed to restore previous clipboard content: {}", e);
            }
        }
        return PasteOutcome::ClipboardOnly;
    }

    // ── Auto-paste: first working backend wins ──
    let chain = resolve_chain(session, paste_preference);
    let mut failures: Vec<String> = Vec::new();
    for backend in chain {
        if backend == PasteBackend::Enigo {
            // Legacy path, byte-for-byte behavior preserved (always reports
            // success, exactly like before Phase 1 — its silent-failure
            // semantics are intentionally untouched for zero X11 regression).
            paste_via_enigo(&mut clipboard, text, previous.as_ref());
            return PasteOutcome::Pasted { backend: "enigo" };
        }
        match try_backend(backend) {
            Ok(()) => {
                // Wait for the target app to consume the clipboard paste before
                // we put `previous` back — 150 ms is enough for the compositor
                // to deliver the synthetic keystroke and the app to read the
                // clipboard (longer is pointless; shorter loses races on GTK/Qt
                // and on high-latency wl-clipboard paths).
                if let Some(prev) = previous {
                    std::thread::sleep(std::time::Duration::from_millis(180));
                    if let Err(e) = clipboard.set_text(prev) {
                        tracing::warn!("Failed to restore previous clipboard content: {}", e);
                    }
                }
                return PasteOutcome::Pasted {
                    backend: backend.name(),
                };
            }
            Err(e) => {
                tracing::debug!(backend = backend.name(), error = %e, "paste: backend failed, trying next");
                failures.push(format!("{} ({e})", backend.name()));
            }
        }
    }

    // Every backend failed: degrade to copy-only (transcript is already on
    // the clipboard — do NOT restore `previous`) and report, instead of
    // failing silently.
    let reason = if failures.is_empty() {
        "No paste backend available — transcript copied to clipboard instead. Press Ctrl+V (Cmd+V on macOS) to paste it manually.".to_string()
    } else {
        format!(
            "Auto-paste failed (tried {}) — transcript copied to clipboard instead. Press Ctrl+V (Cmd+V on macOS) to paste it manually.",
            failures.join(", ")
        )
    };
    tracing::warn!("{reason}");
    PasteOutcome::Degraded { reason }
}

/// Legacy enigo/XTest paste with retries and clipboard verification.
/// Behavior is exactly the pre-Phase-1 `inject_text` auto-paste branch.
fn paste_via_enigo(clipboard: &mut Clipboard, text: &str, previous: Option<&String>) {
    for attempt in 1..=MAX_PASTE_RETRIES {
        std::thread::sleep(std::time::Duration::from_millis(100));

        let mut enigo = match Enigo::new(&Settings::default()) {
            Ok(e) => e,
            Err(e) => {
                tracing::warn!("Failed to create Enigo instance: {}", e);
                // Restore previous clipboard before returning.
                if let Some(prev) = previous {
                    let _ = clipboard.set_text(prev);
                }
                return;
            }
        };

        let _ = enigo.key(PASTE_MODIFIER, Direction::Press);
        let _ = enigo.key(Key::Unicode('v'), Direction::Click);
        let _ = enigo.key(PASTE_MODIFIER, Direction::Release);

        // Brief pause to let the paste land, then verify clipboard hasn't reverted.
        std::thread::sleep(std::time::Duration::from_millis(PASTE_RETRY_DELAY_MS));

        match clipboard.get_text() {
            Ok(current) if current == text => {
                tracing::debug!("Paste verified on attempt {}", attempt);
                break;
            }
            Ok(_) => {
                // Clipboard changed — paste may have landed elsewhere or been intercepted.
                if attempt < MAX_PASTE_RETRIES {
                    tracing::warn!(
                        "Paste verification failed (clipboard changed), retrying ({}/{})",
                        attempt,
                        MAX_PASTE_RETRIES
                    );
                    // Re-set clipboard in case something cleared it.
                    let _ = clipboard.set_text(text);
                } else {
                    tracing::warn!(
                        "Paste verification failed after {} attempts — clipboard may have been overwritten",
                        MAX_PASTE_RETRIES
                    );
                }
            }
            Err(_) => {
                // Can't read clipboard — may have been grabbed by another app. That's okay,
                // the paste likely succeeded. Don't fail hard.
                tracing::debug!("Could not verify paste (clipboard read failed), assuming success");
                break;
            }
        }
    }

    // Best-effort restore of previous clipboard content.
    if let Some(prev) = previous {
        std::thread::sleep(std::time::Duration::from_millis(150));
        if let Err(e) = clipboard.set_text(prev) {
            tracing::warn!("Failed to restore previous clipboard content: {}", e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Serializes tests that mutate `PATH` (the harness runs tests in-thread
    /// parallel within one process).
    static PATH_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn auto_x11_uses_enigo_only() {
        assert_eq!(
            resolve_chain(SessionKind::X11, "auto"),
            vec![PasteBackend::Enigo]
        );
    }

    #[test]
    fn auto_wlroots_tries_wtype_first() {
        assert_eq!(
            resolve_chain(SessionKind::WaylandHyprlandWlroots, "auto"),
            vec![PasteBackend::Wtype, PasteBackend::Dotool, PasteBackend::Ydotool]
        );
        // Unknown Wayland compositors get the full chain: wtype fails fast
        // where the virtual-keyboard protocol is missing.
        assert_eq!(
            resolve_chain(SessionKind::WaylandOther, "auto"),
            vec![PasteBackend::Wtype, PasteBackend::Dotool, PasteBackend::Ydotool]
        );
    }

    #[test]
    fn auto_gnome_kde_never_tries_wtype() {
        let chain = resolve_chain(SessionKind::WaylandGnomeKde, "auto");
        assert_eq!(chain, vec![PasteBackend::Dotool, PasteBackend::Ydotool]);
        assert!(!chain.contains(&PasteBackend::Wtype));
    }

    #[test]
    fn explicit_preferences_pin_one_backend() {
        assert_eq!(resolve_chain(SessionKind::X11, "wtype"), vec![PasteBackend::Wtype]);
        assert_eq!(
            resolve_chain(SessionKind::WaylandHyprlandWlroots, "ydotool"),
            vec![PasteBackend::Ydotool]
        );
        // Unknown preference strings fall back to auto.
        assert_eq!(
            resolve_chain(SessionKind::X11, "bogus"),
            vec![PasteBackend::Enigo]
        );
    }

    #[test]
    fn backend_commands_match_upstream_docs() {
        // 29 = KEY_LEFTCTRL, 47 = KEY_V (linux/input-event-codes.h).
        assert_eq!(
            backend_command(PasteBackend::Wtype),
            Some((
                "wtype",
                vec![
                    "-M".to_string(),
                    "ctrl".to_string(),
                    "v".to_string(),
                    "-m".to_string(),
                    "ctrl".to_string()
                ],
                None
            ))
        );
        assert_eq!(
            backend_command(PasteBackend::Dotool),
            Some(("dotool", Vec::new(), Some(b"key ctrl+v\n".to_vec())))
        );
        assert_eq!(
            backend_command(PasteBackend::Ydotool),
            Some((
                "ydotool",
                vec![
                    "key".to_string(),
                    "29:1".to_string(),
                    "47:1".to_string(),
                    "47:0".to_string(),
                    "29:0".to_string()
                ],
                None
            ))
        );
        assert_eq!(backend_command(PasteBackend::Enigo), None);
    }

    /// Write an executable fake tool into a temp dir for PATH-override tests.
    fn fake_tool(dir: &std::path::Path, name: &str, script: &str) -> bool {
        if std::fs::write(dir.join(name), script).is_err() {
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perms = std::fs::Permissions::from_mode(0o755);
            if std::fs::set_permissions(dir.join(name), perms).is_err() {
                return false;
            }
        }
        true
    }

    fn with_test_path(dir: &std::path::Path) -> Option<std::ffi::OsString> {
        let old = std::env::var_os("PATH");
        std::env::set_var("PATH", dir);
        old
    }

    #[test]
    fn chain_falls_through_to_next_backend_on_failure() {
        let _guard = PATH_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = std::env::temp_dir().join("voiceflow-paste-test-1");
        let _ = std::fs::create_dir_all(&dir);
        assert!(fake_tool(&dir, "wtype", "#!/bin/sh\nexit 1\n"));
        // Fake dotool records that it ran (marker inside the temp dir, so
        // nothing leaks into the repo), then succeeds.
        let marker = dir.join("marker");
        assert!(fake_tool(
            &dir,
            "dotool",
            &format!("#!/bin/sh\ncat > /dev/null\necho ran >> {}\n", marker.display()),
        ));
        let old_path = with_test_path(&dir);

        let mut failures = Vec::new();
        let mut winner: Option<PasteBackend> = None;
        for backend in resolve_chain(SessionKind::WaylandHyprlandWlroots, "auto") {
            if backend == PasteBackend::Enigo {
                break;
            }
            match try_backend(backend) {
                Ok(()) => {
                    winner = Some(backend);
                    break;
                }
                Err(e) => failures.push(e),
            }
        }

        if let Some(old) = old_path {
            std::env::set_var("PATH", old);
        } else {
            std::env::remove_var("PATH");
        }

        assert_eq!(winner, Some(PasteBackend::Dotool));
        assert_eq!(failures.len(), 1);
        assert!(failures[0].contains("wtype"));
        // The winner actually executed (not just resolved).
        assert!(marker.is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_path_means_every_backend_fails() {
        let _guard = PATH_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = std::env::temp_dir().join("voiceflow-paste-test-2");
        let _ = std::fs::create_dir_all(&dir);
        let old_path = with_test_path(&dir);

        let mut attempted = 0;
        for backend in resolve_chain(SessionKind::WaylandGnomeKde, "auto") {
            if backend == PasteBackend::Enigo {
                break;
            }
            attempted += 1;
            assert!(try_backend(backend).is_err());
        }

        if let Some(old) = old_path {
            std::env::set_var("PATH", old);
        } else {
            std::env::remove_var("PATH");
        }
        let _ = std::fs::remove_dir_all(&dir);

        // dotool + ydotool both attempted, both missing.
        assert_eq!(attempted, 2);
    }
}

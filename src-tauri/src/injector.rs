use arboard::Clipboard;
use enigo::{Direction, Enigo, Key, Keyboard, Settings};

// macOS uses Cmd (Meta) for paste; Windows/Linux use Ctrl.
#[cfg(target_os = "macos")]
const PASTE_MODIFIER: Key = Key::Meta;
#[cfg(not(target_os = "macos"))]
const PASTE_MODIFIER: Key = Key::Control;

/// Maximum number of paste retry attempts.
const MAX_PASTE_RETRIES: u32 = 3;

/// Delay between paste retry attempts.
const PASTE_RETRY_DELAY_MS: u64 = 200;

pub fn inject_text(text: &str, auto_paste: bool, copy_only: bool) {
    let mut clipboard = match Clipboard::new() {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!("Failed to access clipboard: {}", e);
            return;
        }
    };

    let previous = clipboard.get_text().ok();

    if let Err(e) = clipboard.set_text(text) {
        tracing::warn!("Failed to set clipboard text: {}", e);
        return;
    }

    // copy_only = true → place transcript on clipboard, then restore after a delay
    // so the user has time to paste manually.
    // Clipboard restore runs on a detached thread so we don't block the caller
    // (which holds the RecordingGuard and would prevent new recordings for 30 s).
    if copy_only {
        tracing::debug!("copy_only mode: transcript placed on clipboard");
        if let Some(prev) = previous {
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(30000));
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
        return;
    }

    if auto_paste {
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
    } else {
        // Neither auto_paste nor copy_only — restore the original clipboard content.
        // The transcript was set on the clipboard but never pasted, so restore it.
        if let Some(prev) = previous {
            if let Err(e) = clipboard.set_text(prev) {
                tracing::warn!("Failed to restore previous clipboard content: {}", e);
            }
        }
    }
}

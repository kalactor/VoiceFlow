use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::Manager;

/// Monotonic counter to guarantee unique history IDs even when two
/// transcriptions complete within the same millisecond.
static ID_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct HistoryEntry {
    pub id: String,
    pub timestamp_ms: u64,
    pub text: String,
    pub duration_seconds: f64,
    pub word_count: u32,
    pub wpm: f64,
}

#[derive(serde::Serialize, Clone, Debug)]
pub struct HistoryStats {
    pub total_entries: usize,
    pub total_words: u64,
    pub total_duration_seconds: f64,
    pub avg_wpm: f64,
    pub best_wpm: f64,
}

const MAX_HISTORY_ENTRIES: usize = 500;

/// Serializes all history file read-modify-write operations to prevent
/// data loss when concurrent calls (e.g. two rapid transcriptions) race.
static HISTORY_LOCK: Mutex<()> = Mutex::new(());

fn history_path(app: &tauri::AppHandle) -> Option<std::path::PathBuf> {
    app.path()
        .app_data_dir()
        .ok()
        .map(|dir| dir.join("history.json"))
}

fn load_entries(path: &std::path::Path) -> Vec<HistoryEntry> {
    let Ok(contents) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    match serde_json::from_str::<Vec<HistoryEntry>>(&contents) {
        Ok(entries) => entries,
        Err(e) => {
            tracing::warn!(
                path = %path.display(),
                "History file is corrupt or unreadable ({}). Starting with empty history.",
                e
            );
            Vec::new()
        }
    }
}

fn save_entries(path: &std::path::Path, entries: &[HistoryEntry]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create history directory: {e}"))?;
    }
    let contents = serde_json::to_string_pretty(entries)
        .map_err(|e| format!("Failed to serialize history: {e}"))?;
    std::fs::write(path, contents)
        .map_err(|e| format!("Failed to save history: {e}"))
}

/// Append a transcription to the history store.
pub fn append_entry(
    app: &tauri::AppHandle,
    text: &str,
    duration_seconds: f64,
) -> Result<(), String> {
    let _lock = HISTORY_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);

    let Some(path) = history_path(app) else {
        return Err("Could not resolve history path".to_string());
    };

    let mut entries = load_entries(&path);

    let word_count = text.split_whitespace().count() as u32;
    let wpm = if duration_seconds > 0.0 {
        (f64::from(word_count) / duration_seconds) * 60.0
    } else {
        0.0
    };

    let timestamp_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;

    let seq = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let entry = HistoryEntry {
        id: format!("hist-{timestamp_ms}-{seq}"),
        timestamp_ms,
        text: text.to_string(),
        duration_seconds,
        word_count,
        wpm,
    };

    entries.insert(0, entry); // newest first
    if entries.len() > MAX_HISTORY_ENTRIES {
        entries.truncate(MAX_HISTORY_ENTRIES);
    }

    save_entries(&path, &entries)
}

// ── Tauri commands ──────────────────────────────────────────────────

#[tauri::command]
pub fn get_history_stats(app: tauri::AppHandle) -> Result<HistoryStats, String> {
    let _lock = HISTORY_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);

    let Some(path) = history_path(&app) else {
        return Err("Could not resolve history path".to_string());
    };
    let entries = load_entries(&path);

    let total_entries = entries.len();
    let total_words: u64 = entries.iter().map(|e| u64::from(e.word_count)).sum();
    let total_duration_seconds = entries.iter().map(|e| e.duration_seconds).sum();

    let avg_wpm = if total_duration_seconds > 0.0 {
        (total_words as f64 / total_duration_seconds) * 60.0
    } else {
        0.0
    };

    let best_wpm = entries.iter().map(|e| e.wpm).fold(0.0_f64, f64::max);

    Ok(HistoryStats {
        total_entries,
        total_words,
        total_duration_seconds,
        avg_wpm,
        best_wpm,
    })
}

#[tauri::command]
pub fn get_history_entries(
    app: tauri::AppHandle,
    limit: usize,
    offset: usize,
) -> Result<Vec<HistoryEntry>, String> {
    let _lock = HISTORY_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);

    let Some(path) = history_path(&app) else {
        return Err("Could not resolve history path".to_string());
    };
    let entries = load_entries(&path);
    let start = offset.min(entries.len());
    let end = (offset + limit).min(entries.len());
    Ok(entries[start..end].to_vec())
}

#[tauri::command]
pub fn delete_history_entry(app: tauri::AppHandle, id: String) -> Result<(), String> {
    let _lock = HISTORY_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);

    let Some(path) = history_path(&app) else {
        return Err("Could not resolve history path".to_string());
    };
    let mut entries = load_entries(&path);
    entries.retain(|e| e.id != id);
    save_entries(&path, &entries)
}

fn format_csv_field(field: &str) -> String {
    // Prevent CSV formula injection (Excel / LibreOffice).
    // Dangerous leading characters are prefixed with a single quote AND the
    // result is always double-quoted so the quote prefix is treated as part
    // of the cell value, not a visible artifact.
    let sanitized = if let Some(first) = field.chars().next() {
        if first == '=' || first == '+' || first == '-' || first == '@' || first == '\t' || first == '\r' {
            format!("'{field}")
        } else {
            field.to_string()
        }
    } else {
        field.to_string()
    };
    // Always double-quote to ensure the prefix is contained within the cell.
    format!("\"{}\"", sanitized.replace('"', "\"\""))
}

fn format_csv_timestamp(timestamp_ms: u64) -> String {
    let d = std::time::UNIX_EPOCH + std::time::Duration::from_millis(timestamp_ms);
    let datetime = chrono::DateTime::<chrono::Local>::from(d);
    datetime.format("%Y-%m-%d %H:%M").to_string()
}

fn format_txt_timestamp(timestamp_ms: u64) -> String {
    let d = std::time::UNIX_EPOCH + std::time::Duration::from_millis(timestamp_ms);
    let datetime = chrono::DateTime::<chrono::Local>::from(d);
    datetime.format("%B %d, %Y at %H:%M").to_string()
}

#[tauri::command]
pub fn export_history_txt(app: tauri::AppHandle) -> Result<String, String> {
    let _lock = HISTORY_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);

    let Some(path) = history_path(&app) else {
        return Err("Could not resolve history path".to_string());
    };
    let entries = load_entries(&path);
    if entries.is_empty() {
        return Err("No history entries to export".to_string());
    }

    let mut lines = vec!["VoiceFlow Transcription History".to_string()];
    lines.push(String::new());

    for (i, entry) in entries.iter().enumerate() {
        let date = format_txt_timestamp(entry.timestamp_ms);
        let num = entries.len() - i;
        lines.push(format!("Entry #{num}"));
        lines.push(format!("  Date:     {date}"));
        lines.push(format!("  Duration: {:.1} s", entry.duration_seconds));
        lines.push(format!("  Words:    {}", entry.word_count));
        lines.push(format!("  WPM:      {:.0}", entry.wpm));
        lines.push(String::new());
        for line in entry.text.lines() {
            lines.push(format!("  {line}"));
        }
        lines.push(String::new());
        lines.push("─".repeat(40));
        lines.push(String::new());
    }

    Ok(lines.join("\n"))
}

#[tauri::command]
pub fn export_history_csv(app: tauri::AppHandle) -> Result<String, String> {
    let _lock = HISTORY_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);

    let Some(path) = history_path(&app) else {
        return Err("Could not resolve history path".to_string());
    };
    let entries = load_entries(&path);
    if entries.is_empty() {
        return Err("No history entries to export".to_string());
    }

    let mut lines = vec!["Date,Text,Duration (s),Words,WPM".to_string()];
    for entry in &entries {
        let date = format_csv_timestamp(entry.timestamp_ms);
        let text = format_csv_field(&entry.text);
        lines.push(format!(
            "{date},{text},{:.2},{},{}",
            entry.duration_seconds, entry.word_count, entry.wpm,
        ));
    }

    Ok(lines.join("\r\n"))
}

#[tauri::command]
pub fn clear_history(app: tauri::AppHandle) -> Result<(), String> {
    let _lock = HISTORY_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);

    let Some(path) = history_path(&app) else {
        return Err("Could not resolve history path".to_string());
    };
    save_entries(&path, &[])
}

use regex::RegexBuilder;
use std::sync::Mutex;
use tauri::Manager;

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct DictionaryEntry {
    pub id: String,
    pub phrase: String,
    pub replacement: String,
}

const MAX_ENTRIES: usize = 200;

/// Cached compiled regexes + a hash of the source entries for invalidation.
type RegexCache = Option<(u64, Vec<(regex::Regex, String)>)>;

/// Serializes all dictionary file read-modify-write operations to prevent
/// data loss when concurrent calls race.
static DICTIONARY_LOCK: Mutex<()> = Mutex::new(());

static REGEX_CACHE: Mutex<RegexCache> = Mutex::new(None);

fn hash_entries(entries: &[DictionaryEntry]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for e in entries {
        e.phrase.hash(&mut h);
        e.replacement.hash(&mut h);
    }
    h.finish()
}

fn get_or_build_regexes(entries: &[DictionaryEntry]) -> Vec<(regex::Regex, String)> {
    let hash = hash_entries(entries);
    {
        let cache = REGEX_CACHE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((cached_hash, ref regexes)) = *cache {
            if cached_hash == hash {
                return regexes.clone();
            }
        }
    }
    // Build fresh
    let regexes: Vec<_> = entries
        .iter()
        .filter_map(|entry| {
            let escaped = regex::escape(&entry.phrase);
            let pattern = format!(r"\b{escaped}\b");
            match RegexBuilder::new(&pattern).case_insensitive(true).build() {
                Ok(re) => Some((re, entry.replacement.clone())),
                Err(e) => {
                    // `regex::escape` should make this unreachable, but skip
                    // the entry rather than crash the app if it ever happens.
                    tracing::warn!("dictionary: skipping invalid pattern '{pattern}': {e}");
                    None
                }
            }
        })
        .collect();
    let mut cache = REGEX_CACHE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    *cache = Some((hash, regexes.clone()));
    regexes
}

fn dictionary_path(app: &tauri::AppHandle) -> Option<std::path::PathBuf> {
    app.path()
        .app_data_dir()
        .ok()
        .map(|dir| dir.join("dictionary.json"))
}

fn load_entries(path: &std::path::Path) -> Vec<DictionaryEntry> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_entries(path: &std::path::Path, entries: &[DictionaryEntry]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create dictionary directory: {e}"))?;
    }
    let contents = serde_json::to_string_pretty(entries)
        .map_err(|e| format!("Failed to serialize dictionary: {e}"))?;
    std::fs::write(path, contents).map_err(|e| format!("Failed to save dictionary: {e}"))
}

/// Apply all dictionary replacements to the given text.
/// Matching is case-insensitive; original casing outside matches is preserved.
/// Uses word-boundary matching so "cat" won't replace inside "concatenate".
/// Compiled regexes are cached and only rebuilt when the dictionary changes.
pub fn apply_dictionary(text: &str, entries: &[DictionaryEntry]) -> String {
    if entries.is_empty() {
        return text.to_string();
    }
    let regexes = get_or_build_regexes(entries);
    let mut result = text.to_string();
    for (re, replacement) in &regexes {
        result = re.replace_all(&result, replacement.as_str()).to_string();
    }
    result
}

pub fn apply_dictionary_from_app(app: &tauri::AppHandle, text: &str) -> String {
    let Some(path) = dictionary_path(app) else {
        return text.to_string();
    };
    let entries = load_entries(&path);
    apply_dictionary(text, &entries)
}

// ── Tauri commands ──────────────────────────────────────────────────

#[tauri::command]
pub fn get_dictionary(app: tauri::AppHandle) -> Result<Vec<DictionaryEntry>, String> {
    let _lock = DICTIONARY_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);

    let Some(path) = dictionary_path(&app) else {
        return Err("Could not resolve dictionary path".to_string());
    };
    Ok(load_entries(&path))
}

#[tauri::command]
pub fn add_dictionary_entry(
    app: tauri::AppHandle,
    phrase: String,
    replacement: String,
) -> Result<(), String> {
    if phrase.trim().is_empty() || replacement.trim().is_empty() {
        return Err("Phrase and replacement must not be empty".to_string());
    }
    let _lock = DICTIONARY_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);

    let Some(path) = dictionary_path(&app) else {
        return Err("Could not resolve dictionary path".to_string());
    };
    let mut entries = load_entries(&path);

    // Prevent duplicates (same phrase).
    let normalized = phrase.trim().to_lowercase();
    if entries.iter().any(|e| e.phrase.trim().to_lowercase() == normalized) {
        return Err("This phrase is already in the dictionary".to_string());
    }

    let entry = DictionaryEntry {
        id: format!("dict-{}", std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()),
        phrase: phrase.trim().to_string(),
        replacement: replacement.trim().to_string(),
    };
    entries.insert(0, entry); // newest first (consistent with history.rs)
    if entries.len() > MAX_ENTRIES {
        entries.truncate(MAX_ENTRIES); // keeps the 200 newest entries
    }
    save_entries(&path, &entries)
}

#[tauri::command]
pub fn remove_dictionary_entry(app: tauri::AppHandle, id: String) -> Result<(), String> {
    let _lock = DICTIONARY_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);

    let Some(path) = dictionary_path(&app) else {
        return Err("Could not resolve dictionary path".to_string());
    };
    let mut entries = load_entries(&path);
    entries.retain(|e| e.id != id);
    save_entries(&path, &entries)
}

#[tauri::command]
pub fn update_dictionary_entry(
    app: tauri::AppHandle,
    id: String,
    phrase: String,
    replacement: String,
) -> Result<(), String> {
    if phrase.trim().is_empty() || replacement.trim().is_empty() {
        return Err("Phrase and replacement must not be empty".to_string());
    }
    let _lock = DICTIONARY_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);

    let Some(path) = dictionary_path(&app) else {
        return Err("Could not resolve dictionary path".to_string());
    };
    let mut entries = load_entries(&path);
    if let Some(entry) = entries.iter_mut().find(|e| e.id == id) {
        entry.phrase = phrase.trim().to_string();
        entry.replacement = replacement.trim().to_string();
        save_entries(&path, &entries)
    } else {
        Err("Entry not found".to_string())
    }
}

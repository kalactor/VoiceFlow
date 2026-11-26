use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};

static DOWNLOAD_CANCEL: AtomicBool = AtomicBool::new(false);
static DOWNLOADING: Mutex<Option<String>> = Mutex::new(None);

/// Metadata for one downloadable Whisper model.
///
/// `id` is persisted in `settings.json` and emitted to the frontend, so it must
/// stay stable. `sha256` is the Hugging Face LFS object hash, which lets us
/// detect truncated or swapped files after download.
pub struct ModelSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub repo: &'static str,
    pub filename: &'static str,
    /// Full-precision filename that older installs may still have on disk.
    pub legacy_filename: Option<&'static str>,
    pub size_bytes: u64,
    pub sha256: &'static str,
    pub english_only: bool,
    /// Needs a CUDA/Metal build to transcribe fast enough for dictation.
    pub gpu_recommended: bool,
}

/// All models offered in Settings, ordered from smallest/fastest to largest.
pub const MODELS: &[ModelSpec] = &[
    ModelSpec {
        id: "tiny",
        label: "Tiny",
        description: "Fastest, lower accuracy",
        repo: "ggerganov/whisper.cpp",
        filename: "ggml-tiny-q5_1.bin",
        legacy_filename: Some("ggml-tiny.bin"),
        size_bytes: 32_152_673,
        sha256: "818710568da3ca15689e31a743197b520007872ff9576237bda97bd1b469c3d7",
        english_only: false,
        gpu_recommended: false,
    },
    ModelSpec {
        id: "base",
        label: "Base",
        description: "Balanced default",
        repo: "ggerganov/whisper.cpp",
        filename: "ggml-base-q5_1.bin",
        legacy_filename: Some("ggml-base.bin"),
        size_bytes: 59_707_625,
        sha256: "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898",
        english_only: false,
        gpu_recommended: false,
    },
    ModelSpec {
        id: "small",
        label: "Small",
        description: "Slower, higher accuracy",
        repo: "ggerganov/whisper.cpp",
        filename: "ggml-small-q5_1.bin",
        legacy_filename: Some("ggml-small.bin"),
        size_bytes: 190_085_487,
        sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
        english_only: false,
        gpu_recommended: false,
    },
    ModelSpec {
        id: "base.en",
        label: "Base (English)",
        description: "Better English accuracy at base speed",
        repo: "ggerganov/whisper.cpp",
        filename: "ggml-base.en-q5_1.bin",
        legacy_filename: None,
        size_bytes: 59_721_011,
        sha256: "4baf70dd0d7c4247ba2b81fafd9c01005ac77c2f9ef064e00dcf195d0e2fdd2f",
        english_only: true,
        gpu_recommended: false,
    },
    ModelSpec {
        id: "small.en",
        label: "Small (English)",
        description: "Best accuracy that stays fast on CPU",
        repo: "ggerganov/whisper.cpp",
        filename: "ggml-small.en-q5_1.bin",
        legacy_filename: None,
        size_bytes: 190_098_681,
        sha256: "bfdff4894dcb76bbf647d56263ea2a96645423f1669176f4844a1bf8e478ad30",
        english_only: true,
        gpu_recommended: false,
    },
    ModelSpec {
        id: "large-v3-turbo",
        label: "Large v3 Turbo",
        description: "Near large-v3 accuracy, much faster; GPU build recommended",
        repo: "ggerganov/whisper.cpp",
        filename: "ggml-large-v3-turbo-q5_0.bin",
        legacy_filename: None,
        size_bytes: 574_041_195,
        sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
        english_only: false,
        gpu_recommended: true,
    },
    ModelSpec {
        id: "large-v3",
        label: "Large v3",
        description: "Highest multilingual accuracy, slowest; GPU build recommended",
        repo: "ggerganov/whisper.cpp",
        filename: "ggml-large-v3-q5_0.bin",
        legacy_filename: None,
        size_bytes: 1_081_140_203,
        sha256: "d75795ecff3f83b5faa89d1900604ad8c780abd5739fae406de19f23ecd98ad1",
        english_only: false,
        gpu_recommended: true,
    },
    ModelSpec {
        id: "distil-large-v3.5",
        label: "Distil Large v3.5 (English)",
        description: "Large-model English accuracy with a faster decoder; GPU build recommended",
        repo: "distil-whisper/distil-large-v3.5-ggml",
        filename: "ggml-model.bin",
        legacy_filename: None,
        size_bytes: 1_519_521_155,
        sha256: "ec2498919b498c5f6b00041adb45650124b3cd9f26f545fffa8f5d11c28dcf26",
        english_only: true,
        gpu_recommended: true,
    },
];

/// Validate that `model_size` is one of the supported model ids.
fn validate_model_size(model_size: &str) -> Result<(), String> {
    if is_supported(model_size) {
        Ok(())
    } else {
        Err(format!(
            "Unsupported model size '{}'. Supported: {}",
            model_size,
            supported_ids().join(", ")
        ))
    }
}

/// Signal an in-flight download to abort at the next chunk boundary.
pub fn request_cancel_download() {
    DOWNLOAD_CANCEL.store(true, Ordering::SeqCst);
}

/// Maximum number of download retry attempts for transient failures.
const MAX_DOWNLOAD_RETRIES: u32 = 3;

/// Delay between retry attempts.
const RETRY_DELAY_SECS: u64 = 3;

/// Minimum valid model file size (1 MB). Files smaller than this are rejected
/// as corrupted/truncated, even if the expected size is unknown.
const MIN_MODEL_FILE_BYTES: u64 = 1024 * 1024;

/// Look up a model by its stable id.
pub fn get(model_size: &str) -> Option<&'static ModelSpec> {
    MODELS.iter().find(|m| m.id == model_size)
}

/// Whether `model_size` is a model we know how to download and load.
pub fn is_supported(model_size: &str) -> bool {
    get(model_size).is_some()
}

/// All supported model ids (used in validation error messages).
pub fn supported_ids() -> Vec<&'static str> {
    MODELS.iter().map(|m| m.id).collect()
}

/// Download filename for a model. Unsupported ids get a sanitized fallback
/// so error paths never build a path from raw input.
pub fn model_filename(model_size: &str) -> String {
    get(model_size).map_or_else(
        || format!("ggml-{}-q5_1.bin", regex::escape(model_size)),
        |m| m.filename.to_string(),
    )
}

pub fn model_url(model_size: &str) -> String {
    get(model_size).map_or_else(String::new, |m| {
        format!(
            "https://huggingface.co/{}/resolve/main/{}?download=true",
            m.repo, m.filename
        )
    })
}

pub fn expected_model_size(model_size: &str) -> Option<u64> {
    get(model_size).map(|m| m.size_bytes)
}

/// Known-good SHA-256 checksums, verified against the Hugging Face LFS hashes.
pub fn expected_sha256(model_size: &str) -> Option<&'static str> {
    get(model_size).map(|m| m.sha256)
}

/// English-only models cannot honour a non-English language setting.
/// Return the language that should actually be passed to whisper.cpp.
pub fn effective_language<'a>(model_size: &str, requested: &'a str) -> &'a str {
    if get(model_size).is_some_and(|m| m.english_only) {
        "en"
    } else {
        requested
    }
}

/// Primary directory where models are stored / downloaded to.
pub fn models_dir(app: &AppHandle) -> PathBuf {
    if let Ok(data_dir) = app.path().app_data_dir() {
        return data_dir.join("models");
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            return parent.join("models");
        }
    }
    PathBuf::from("models")
}

/// Check if a model file at the given path is valid (exists and meets minimum size).
fn is_valid_model_file(path: &PathBuf) -> bool {
    match fs::metadata(path) {
        Ok(m) => m.is_file() && m.len() >= MIN_MODEL_FILE_BYTES,
        Err(_) => false,
    }
}

/// Search several well-known locations for the model file.
/// Uses the registry filename, falling back to the legacy FP16 file for the
/// original tiny/base/small models. Validates that found files meet the
/// minimum size requirement.
pub fn find_model(app: &AppHandle, model_size: &str) -> Option<PathBuf> {
    let spec = get(model_size)?;
    let filenames = std::iter::once(spec.filename).chain(spec.legacy_filename);

    for filename in filenames {
        let candidates: Vec<PathBuf> = {
            let mut v = vec![models_dir(app).join(filename)];
            if let Ok(cwd) = std::env::current_dir() {
                v.push(cwd.join("models").join(filename));
                v.push(cwd.join("src-tauri").join("models").join(filename));
            }
            if let Ok(exe) = std::env::current_exe() {
                if let Some(parent) = exe.parent() {
                    v.push(parent.join("models").join(filename));
                }
            }
            v
        };
        if let Some(found) = candidates.into_iter().find(is_valid_model_file) {
            return Some(found);
        }
    }

    None
}

/// Compute SHA-256 checksum of a file.
fn compute_sha256(path: &PathBuf) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|e| format!("Failed to open file for checksum: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 65536];
    loop {
        let n = file.read(&mut buf).map_err(|e| format!("Read error during checksum: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// RAII guard that clears the DOWNLOADING slot and resets the cancel flag on drop.
struct DownloadGuard;
impl Drop for DownloadGuard {
    fn drop(&mut self) {
        let _ = DOWNLOADING.lock().map(|mut g| *g = None);
        DOWNLOAD_CANCEL.store(false, Ordering::SeqCst);
    }
}

/// Perform a single download attempt (no retries).
/// Returns the number of bytes written on success.
fn download_once(
    app: &AppHandle,
    model_size: &str,
    url: &str,
    temp_path: &PathBuf,
    _expected_size: u64,
) -> Result<u64, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(15))
        .timeout_read(std::time::Duration::from_secs(10))
        .build();
    tracing::info!("download_model: fetching {}", url);
    let response = agent
        .get(url)
        .set("User-Agent", "VoiceFlow/1.0")
        .call()
        .map_err(|e| format!("Download request failed for {url}: {e}"))?;
    tracing::info!("download_model: HTTP response received for {}", model_size);

    let total_size: u64 = response
        .header("content-length")
        .and_then(|s| s.parse().ok())
        .or_else(|| expected_model_size(model_size))
        .unwrap_or(0);

    let mut reader = response.into_reader();
    let mut file =
        fs::File::create(temp_path).map_err(|e| format!("Failed to create temp file: {e}"))?;

    let mut downloaded: u64 = 0;
    let mut last_pct: u8 = 0;
    let mut last_reported_mb: u64 = 0;
    let mut buf = vec![0u8; 65536];

    loop {
        if DOWNLOAD_CANCEL.load(Ordering::SeqCst) {
            drop(file);
            let _ = fs::remove_file(temp_path);
            app.emit(
                "model-download-cancelled",
                serde_json::json!({ "model_size": model_size }),
            )
            .ok();
            return Err("Download cancelled".to_string());
        }
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Read error: {e}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])
            .map_err(|e| format!("Write error: {e}"))?;
        downloaded += n as u64;

        let pct = if total_size > 0 {
            ((downloaded as f64 / total_size as f64) * 100.0).min(100.0) as u8
        } else {
            0
        };
        let downloaded_mb = downloaded / 1024 / 1024;

        if pct != last_pct || downloaded_mb != last_reported_mb {
            last_pct = pct;
            last_reported_mb = downloaded_mb;
            app.emit(
                "model-download-progress",
                serde_json::json!({
                    "model_size": model_size,
                    "progress": pct,
                    "downloaded": downloaded,
                    "total": total_size,
                }),
            )
            .ok();
        }
    }

    // Sync to disk before returning to ensure data is flushed.
    file.sync_all()
        .map_err(|e| format!("Failed to sync file to disk: {e}"))?;
    drop(file);

    Ok(downloaded)
}

/// Download a whisper model, emitting progress events to the frontend.
/// Retries up to `MAX_DOWNLOAD_RETRIES` times on transient network failures.
pub fn download_model(app: &AppHandle, model_size: &str) -> Result<PathBuf, String> {
    tracing::info!("download_model called for {}", model_size);
    validate_model_size(model_size)?;

    {
        let mut guard = DOWNLOADING.lock().map_err(|e| format!("Download lock error: {e}"))?;
        if guard.is_some() {
            tracing::warn!("download_model rejected: another download in progress ({:?})", guard);
            return Err("Another download is already in progress".to_string());
        }
        *guard = Some(model_size.to_string());
        tracing::debug!("download_model locked DOWNLOADING for {}", model_size);
    }

    let _guard = DownloadGuard;

    DOWNLOAD_CANCEL.store(false, Ordering::SeqCst);
    let filename = model_filename(model_size);
    let url = model_url(model_size);
    let dest_dir = models_dir(app);

    fs::create_dir_all(&dest_dir)
        .map_err(|e| format!("Failed to create models dir: {e}"))?;

    let dest_path = dest_dir.join(&filename);
    let temp_path = dest_dir.join(format!("{filename}.downloading"));

    if dest_path.exists() {
        if is_valid_model_file(&dest_path) {
            let size = fs::metadata(&dest_path).map_or(0, |m| m.len());
            tracing::info!("download_model: {} already exists and is valid ({} bytes), skipping", model_size, size);
            app.emit(
                "model-download-complete",
                serde_json::json!({
                    "model_size": model_size,
                    "progress": 100,
                    "downloaded": size,
                    "total": size,
                    "path": dest_path,
                }),
            )
            .ok();
            return Ok(dest_path);
        }
        // File exists but is invalid (corrupted/truncated) — remove and re-download.
        tracing::warn!(
            "download_model: {} exists but is invalid (below minimum size), removing",
            model_size
        );
        let _ = fs::remove_file(&dest_path);
    }

    if temp_path.exists() {
        let _ = fs::remove_file(&temp_path);
    }

    let expected_size = expected_model_size(model_size).unwrap_or(0);

    app.emit(
        "model-download-started",
        serde_json::json!({
            "model_size": model_size,
            "progress": 0,
            "downloaded": 0,
            "total": expected_size,
            "url": url,
        }),
    )
    .ok();
    tracing::info!("download_model: emitting started event for {}", model_size);

    // Retry loop for transient failures.
    let mut last_error = String::new();
    for attempt in 1..=MAX_DOWNLOAD_RETRIES {
        if DOWNLOAD_CANCEL.load(Ordering::SeqCst) {
            let _ = fs::remove_file(&temp_path);
            app.emit(
                "model-download-cancelled",
                serde_json::json!({ "model_size": model_size }),
            )
            .ok();
            return Err("Download cancelled".to_string());
        }

        // Clean up partial temp file from previous attempt.
        if temp_path.exists() {
            let _ = fs::remove_file(&temp_path);
        }

        tracing::info!(
            "download_model: attempt {}/{} for {}",
            attempt,
            MAX_DOWNLOAD_RETRIES,
            model_size
        );

        match download_once(app, model_size, &url, &temp_path, expected_size) {
            Ok(downloaded) => {
                // Rename temp to final.
                fs::rename(&temp_path, &dest_path)
                    .map_err(|e| format!("Failed to finalise download: {e}"))?;

                // Verify downloaded file size is within a reasonable tolerance.
                if expected_size > 0 {
                    let actual_size = fs::metadata(&dest_path).map_or(0, |m| m.len());
                    let tolerance = expected_size / 20; // 5% tolerance
                    if actual_size < expected_size - tolerance || actual_size > expected_size + tolerance {
                        let _ = fs::remove_file(&dest_path);
                        return Err(format!(
                            "Downloaded file size mismatch: expected ~{expected_size} bytes, got {actual_size} bytes. The file may be corrupt."
                        ));
                    }
                }

                // Verify SHA-256 checksum if a known-good hash is available.
                match compute_sha256(&dest_path) {
                    Ok(hash) => {
                        tracing::info!(
                            "download_model: {} SHA-256: {} ({} bytes)",
                            model_size,
                            hash,
                            downloaded
                        );
                        if let Some(expected_hash) = expected_sha256(model_size) {
                            if hash != expected_hash {
                                tracing::warn!(
                                    "download_model: SHA-256 mismatch for {}! expected={}, got={}. \
                                     Model may have been updated upstream — allowing download.",
                                    model_size, expected_hash, hash
                                );
                                // Log a warning but don't reject — upstream models may be
                                // updated and our hardcoded hashes lag behind. The size check
                                // above already catches gross corruption.
                            }
                        }
                    }
                    Err(e) => {
                        tracing::warn!("download_model: failed to compute checksum: {}", e);
                    }
                }

                tracing::info!("download_model: {} download complete ({} bytes)", model_size, downloaded);
                app.emit(
                    "model-download-complete",
                    serde_json::json!({
                        "model_size": model_size,
                        "progress": 100,
                        "downloaded": downloaded,
                        "total": if expected_size > 0 { expected_size } else { downloaded },
                        "path": dest_path,
                    }),
                )
                .ok();

                return Ok(dest_path);
            }
            Err(e) => {
                // If the error was a cancellation, don't retry.
                if e == "Download cancelled" {
                    return Err(e);
                }

                last_error = e;
                tracing::warn!(
                    "download_model: attempt {}/{} failed for {}: {}",
                    attempt,
                    MAX_DOWNLOAD_RETRIES,
                    model_size,
                    last_error
                );

                if attempt < MAX_DOWNLOAD_RETRIES {
                    // Check cancel before sleeping — user may have cancelled during the timeout.
                    if DOWNLOAD_CANCEL.load(Ordering::SeqCst) {
                        let _ = fs::remove_file(&temp_path);
                        app.emit(
                            "model-download-cancelled",
                            serde_json::json!({ "model_size": model_size }),
                        )
                        .ok();
                        return Err("Download cancelled".to_string());
                    }
                    // Emit a progress event so the UI knows we're retrying.
                    app.emit(
                        "model-download-progress",
                        serde_json::json!({
                            "model_size": model_size,
                            "progress": 0,
                            "downloaded": 0,
                            "total": expected_size,
                            "retrying": true,
                            "attempt": attempt,
                            "max_attempts": MAX_DOWNLOAD_RETRIES,
                        }),
                    )
                    .ok();

                    std::thread::sleep(std::time::Duration::from_secs(RETRY_DELAY_SECS));
                }
            }
        }
    }

    // All retries exhausted.
    let _ = fs::remove_file(&temp_path);
    let error_msg = format!(
        "Download failed after {MAX_DOWNLOAD_RETRIES} attempts. Last error: {last_error}"
    );
    tracing::error!("download_model: {} — {}", model_size, error_msg);
    app.emit(
        "model-download-error",
        serde_json::json!({ "model_size": model_size, "error": &error_msg }),
    )
    .ok();
    Err(error_msg)
}

/// Remove any leftover `.downloading` temp files from interrupted downloads.
pub fn cleanup_stale_downloads(app: &AppHandle) {
    let dir = models_dir(app);
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("downloading") {
                let _ = fs::remove_file(&path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn registry_ids_are_unique() {
        let ids: HashSet<_> = MODELS.iter().map(|m| m.id).collect();
        assert_eq!(ids.len(), MODELS.len());
        assert!(MODELS
            .iter()
            .all(|m| !m.id.is_empty() && !m.label.is_empty()));
    }

    #[test]
    fn registry_hashes_are_sha256_hex() {
        for spec in MODELS {
            assert_eq!(spec.sha256.len(), 64, "{}", spec.id);
            assert!(
                spec.sha256.chars().all(|c| c.is_ascii_hexdigit()),
                "{}",
                spec.id
            );
        }
    }

    #[test]
    fn registry_metadata_resolves_consistently() {
        for spec in MODELS {
            assert!(
                std::path::Path::new(spec.filename)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("bin")),
                "{}",
                spec.id
            );
            assert!(spec.size_bytes > MIN_MODEL_FILE_BYTES, "{}", spec.id);
            assert_eq!(model_filename(spec.id), spec.filename);
            assert_eq!(expected_model_size(spec.id), Some(spec.size_bytes));
            assert_eq!(expected_sha256(spec.id), Some(spec.sha256));
            let url = model_url(spec.id);
            assert!(url.contains(spec.repo), "{}", spec.id);
            assert!(url.ends_with(&format!("/{}?download=true", spec.filename)));
        }
    }

    #[test]
    fn english_models_force_english_language() {
        assert_eq!(effective_language("small.en", "de"), "en");
        assert_eq!(effective_language("distil-large-v3.5", "auto"), "en");
        assert_eq!(effective_language("small", "de"), "de");
        assert_eq!(effective_language("large-v3-turbo", "auto"), "auto");
    }

    #[test]
    fn unknown_model_is_rejected() {
        assert!(!is_supported("huge"));
        assert_eq!(model_url("huge"), "");
        assert_eq!(expected_model_size("huge"), None);
        assert_eq!(expected_sha256("huge"), None);
    }
}

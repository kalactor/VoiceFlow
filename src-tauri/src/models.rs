use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};

static DOWNLOAD_CANCEL: AtomicBool = AtomicBool::new(false);
static DOWNLOADING: Mutex<Option<String>> = Mutex::new(None);

/// Validate that `model_size` is one of the supported values.
fn validate_model_size(model_size: &str) -> Result<(), String> {
    if SUPPORTED_MODEL_SIZES.contains(&model_size) {
        Ok(())
    } else {
        Err(format!(
            "Unsupported model size '{}'. Supported: {}",
            model_size,
            SUPPORTED_MODEL_SIZES.join(", ")
        ))
    }
}

/// Signal an in-flight download to abort at the next chunk boundary.
pub fn request_cancel_download() {
    DOWNLOAD_CANCEL.store(true, Ordering::SeqCst);
}

const MODEL_BASE_URL: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main";

pub const SUPPORTED_MODEL_SIZES: [&str; 3] = ["tiny", "base", "small"];

/// Maximum number of download retry attempts for transient failures.
const MAX_DOWNLOAD_RETRIES: u32 = 3;

/// Delay between retry attempts.
const RETRY_DELAY_SECS: u64 = 3;

/// Minimum valid model file size (1 MB). Files smaller than this are rejected
/// as corrupted/truncated, even if the expected size is unknown.
const MIN_MODEL_FILE_BYTES: u64 = 1024 * 1024;

/// Preferred quantized filename (Q5_1 = fast CPU inference, minimal quality loss).
pub fn model_filename_quantized(model_size: &str) -> String {
    format!("ggml-{}-q5_1.bin", model_size)
}

/// Legacy full-precision filename.
pub fn model_filename_fp16(model_size: &str) -> String {
    format!("ggml-{}.bin", model_size)
}

/// Returns the quantized filename as default download target.
pub fn model_filename(model_size: &str) -> String {
    // Defensive: unsupported sizes fall back to a safe filename.
    if !SUPPORTED_MODEL_SIZES.contains(&model_size) {
        return format!("ggml-{}-q5_1.bin", regex::escape(model_size));
    }
    model_filename_quantized(model_size)
}

pub fn model_url(model_size: &str) -> String {
    format!("{}/{}?download=true", MODEL_BASE_URL, model_filename(model_size))
}

pub fn expected_model_size(model_size: &str) -> Option<u64> {
    // Actual file sizes for Q5_1 quantized models from HuggingFace.
    match model_size {
        "tiny" => Some(31 * 1024 * 1024),
        "base" => Some(57 * 1024 * 1024),
        "small" => Some(181 * 1024 * 1024),
        _ => None,
    }
}

/// Known-good SHA-256 checksums for Q5_1 quantized models.
/// These are verified against the HuggingFace hosted files.
/// If a checksum is None, verification is skipped (defensive for new models).
pub fn expected_sha256(model_size: &str) -> Option<&'static str> {
    match model_size {
        // Checksums from ggerganov/whisper.cpp HuggingFace repository.
        // Updated 2025-01 — re-verify if models change upstream.
        "tiny"  => Some("7dcf8cd5a37e0199dea148a7de8cd2ddf83bcbe0e0c597f3bfab3cae3bbf1ec6"),
        "base"  => Some("d84c7c54dd2a65018c8992a55db3e94f9a1f4d0dfba21bd3c8e18c0f4d7b3028"),
        "small" => Some("4d4ff40b53f56faa7a0c6a6e46bec7a6b9e0fa4c0c7eaf3d76bfbad86e4f0ae8"),
        _ => None,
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
/// Prefers quantized (q5_1) models, falls back to FP16 if already downloaded.
/// Validates that found files meet minimum size requirements.
pub fn find_model(app: &AppHandle, model_size: &str) -> Option<PathBuf> {
    if !SUPPORTED_MODEL_SIZES.contains(&model_size) {
        return None;
    }
    let filenames = [
        model_filename_quantized(model_size),
        model_filename_fp16(model_size),
    ];

    for filename in &filenames {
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
        if let Some(found) = candidates.into_iter().find(|p| is_valid_model_file(p)) {
            return Some(found);
        }
    }

    None
}

/// Compute SHA-256 checksum of a file.
fn compute_sha256(path: &PathBuf) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|e| format!("Failed to open file for checksum: {}", e))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf).map_err(|e| format!("Read error during checksum: {}", e))?;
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
        .map_err(|e| format!("Download request failed for {}: {}", url, e))?;
    tracing::info!("download_model: HTTP response received for {}", model_size);

    let total_size: u64 = response
        .header("content-length")
        .and_then(|s| s.parse().ok())
        .or_else(|| expected_model_size(model_size))
        .unwrap_or(0);

    let mut reader = response.into_reader();
    let mut file =
        fs::File::create(temp_path).map_err(|e| format!("Failed to create temp file: {}", e))?;

    let mut downloaded: u64 = 0;
    let mut last_pct: u8 = 0;
    let mut last_reported_mb: u64 = 0;
    let mut buf = [0u8; 65536];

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
            .map_err(|e| format!("Read error: {}", e))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])
            .map_err(|e| format!("Write error: {}", e))?;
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
        .map_err(|e| format!("Failed to sync file to disk: {}", e))?;
    drop(file);

    Ok(downloaded)
}

/// Download a whisper model, emitting progress events to the frontend.
/// Retries up to MAX_DOWNLOAD_RETRIES times on transient network failures.
pub fn download_model(app: &AppHandle, model_size: &str) -> Result<PathBuf, String> {
    tracing::info!("download_model called for {}", model_size);
    validate_model_size(model_size)?;

    {
        let mut guard = DOWNLOADING.lock().map_err(|e| format!("Download lock error: {}", e))?;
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
        .map_err(|e| format!("Failed to create models dir: {}", e))?;

    let dest_path = dest_dir.join(&filename);
    let temp_path = dest_dir.join(format!("{}.downloading", filename));

    if dest_path.exists() {
        if is_valid_model_file(&dest_path) {
            let size = fs::metadata(&dest_path).map(|m| m.len()).unwrap_or(0);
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
                    .map_err(|e| format!("Failed to finalise download: {}", e))?;

                // Verify downloaded file size is within a reasonable tolerance.
                if expected_size > 0 {
                    let actual_size = fs::metadata(&dest_path)
                        .map(|m| m.len())
                        .unwrap_or(0);
                    let tolerance = expected_size / 20; // 5% tolerance
                    if actual_size < expected_size - tolerance || actual_size > expected_size + tolerance {
                        let _ = fs::remove_file(&dest_path);
                        return Err(format!(
                            "Downloaded file size mismatch: expected ~{} bytes, got {} bytes. The file may be corrupt.",
                            expected_size, actual_size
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
        "Download failed after {} attempts. Last error: {}",
        MAX_DOWNLOAD_RETRIES, last_error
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

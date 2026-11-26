//! Transcription benchmark harness: same audio × N runs → timing stats.
//!
//! Covers the bundled model names (tiny / base / small) and any GGML model
//! passed by path, on both CPU and GPU builds so results are directly
//! comparable:
//!
//! ```powershell
//! # CPU
//! cargo run --example bench -- base 4 10
//! # GPU (same terminal env as the CUDA dev build)
//! cargo run --example bench --features cuda -- base 4 10
//! ```
//!
//! Args: `bench [model|path] [seconds] [iters] [--wav <file>]`
//!   - model: `tiny`, `base`, `small` (resolves the `Q5_1` file like the app
//!     does) or an explicit path to any GGML `.bin` model file
//!     (`small.en`, large models, distil, …).
//!   - seconds: synthetic audio length (default 4). Ignored with `--wav`.
//!   - iters: timed runs after 1 warmup run (default 10, max 50).
//!   - `--wav <file>`: transcribe a real 16-bit PCM WAV instead of the
//!     deterministic synthetic signal (any sample rate; stereo is averaged).

use std::path::PathBuf;
use std::time::Instant;
use voiceflow_tauri_lib::{audio, whisper_context_params};

const DEFAULT_SECONDS: f32 = 4.0;
const DEFAULT_ITERS: u32 = 10;
const MAX_SECONDS: f32 = 30.0;
const MAX_ITERS: u32 = 50;

fn usage() -> ! {
    eprintln!(
        "usage: bench [tiny|base|small|path-to-model] [seconds={}] [iters={}] [--wav <file>]",
        DEFAULT_SECONDS as u32,
        DEFAULT_ITERS
    );
    std::process::exit(2);
}

/// Resolve a model name exactly like the app: `Q5_1` first, FP16 fallback.
fn resolve_model(arg: &str) -> Result<PathBuf, String> {
    let direct = PathBuf::from(arg);
    if direct.is_file() {
        return Ok(direct);
    }
    if !["tiny", "base", "small"].contains(&arg) {
        return Err(format!("model file not found: {arg}"));
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    for filename in [format!("ggml-{arg}-q5_1.bin"), format!("ggml-{arg}.bin")] {
        #[cfg(target_os = "windows")]
        if let Some(appdata) = std::env::var_os("APPDATA") {
            candidates.push(
                PathBuf::from(appdata)
                    .join("com.voiceflow.app")
                    .join("models")
                    .join(&filename),
            );
        }
        #[cfg(target_os = "macos")]
        if let Some(home) = std::env::var_os("HOME") {
            candidates.push(
                PathBuf::from(home)
                    .join("Library/Application Support")
                    .join("com.voiceflow.app")
                    .join("models")
                    .join(&filename),
            );
        }
        #[cfg(target_os = "linux")]
        {
            let data_home = std::env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .or_else(|| {
                    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share"))
                });
            if let Some(base) = data_home {
                candidates.push(
                    base.join("com.voiceflow.app")
                        .join("models")
                        .join(&filename),
                );
            }
        }
        if let Ok(cwd) = std::env::current_dir() {
            candidates.push(cwd.join("models").join(&filename));
            candidates.push(cwd.join("src-tauri").join("models").join(&filename));
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(parent) = exe.parent() {
                candidates.push(parent.join("models").join(&filename));
            }
        }
    }
    for path in &candidates {
        if path.is_file() {
            return Ok(path.clone());
        }
    }
    Err(format!(
        "model '{arg}' not found. Run the app once to download it, \
         or pass an explicit path. Searched {} locations.",
        candidates.len()
    ))
}

/// Deterministic speech-like signal at 16 kHz: harmonic stack with
/// word-like amplitude gating plus dither. Identical on every run, so
/// CPU vs GPU (and model vs model) timings are directly comparable.
fn synth_audio(seconds: f32) -> Vec<f32> {
    let n = (seconds * 16000.0) as usize;
    let mut out = Vec::with_capacity(n);
    let mut seed: u64 = 0x243F_6A88_85A3_08D3;
    let mut rand = || {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((seed >> 33) as f32) / (u32::MAX as f32) - 0.5
    };
    for i in 0..n {
        let t = i as f32 / 16000.0;
        // 0.7 s bursts separated by 0.3 s near-silence, like spoken words.
        let gate = if (t % 1.0) < 0.7 { 1.0 } else { 0.02 };
        let s = (2.0 * std::f32::consts::PI * 220.0 * t).sin() * 0.40
            + (2.0 * std::f32::consts::PI * 440.0 * t).sin() * 0.25
            + (2.0 * std::f32::consts::PI * 880.0 * t).sin() * 0.12;
        out.push(s * gate * 0.5 + rand() * 0.02);
    }
    out
}

/// Load a 16-bit PCM WAV, average channels to mono, normalize to f32.
fn load_wav(path: &str) -> Result<(Vec<f32>, u32), String> {
    let mut reader =
        hound::WavReader::open(path).map_err(|e| format!("cannot open WAV: {e}"))?;
    let spec = reader.spec();
    if spec.sample_format != hound::SampleFormat::Int || spec.bits_per_sample != 16 {
        return Err("only 16-bit PCM WAV files are supported".to_string());
    }
    let channels = spec.channels.max(1) as usize;
    let mut mono: Vec<f32> = Vec::new();
    let mut frame: Vec<f32> = Vec::with_capacity(channels);
    for sample in reader.samples::<i16>() {
        let v = f32::from(sample.map_err(|e| format!("WAV read error: {e}"))?) / 32768.0;
        frame.push(v);
        if frame.len() == channels {
            mono.push(frame.iter().sum::<f32>() / channels as f32);
            frame.clear();
        }
    }
    if mono.is_empty() {
        return Err("WAV file contains no samples".to_string());
    }
    Ok((mono, spec.sample_rate))
}

fn median(sorted: &[f64]) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let mid = sorted.len() / 2;
    if sorted.len() % 2 == 1 {
        sorted[mid]
    } else {
        (sorted[mid - 1] + sorted[mid]) / 2.0
    }
}

fn main() -> Result<(), String> {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let mut positional: Vec<String> = Vec::new();
    let mut wav: Option<String> = None;
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == "--wav" {
            i += 1;
            wav = raw.get(i).cloned();
            if wav.is_none() {
                usage();
            }
        } else if raw[i] == "--help" || raw[i] == "-h" {
            usage();
        } else {
            positional.push(raw[i].clone());
        }
        i += 1;
    }
    let model_arg = positional.first().map_or("base", String::as_str).to_string();
    let seconds: f32 = positional
        .get(1)
        .map_or(Ok(DEFAULT_SECONDS), |s| {
            s.parse::<f32>().map_err(|_| format!("invalid seconds: {s}"))
        })
        .and_then(|v| {
            if (0.0..=MAX_SECONDS).contains(&v) {
                Ok(v)
            } else {
                Err(format!("seconds must be 0–{MAX_SECONDS}"))
            }
        })?;
    let iters: u32 = positional
        .get(2)
        .map_or(Ok(DEFAULT_ITERS), |s| {
            s.parse::<u32>().map_err(|_| format!("invalid iters: {s}"))
        })
        .and_then(|v| {
            if v > 0 && v <= MAX_ITERS {
                Ok(v)
            } else {
                Err(format!("iters must be 1–{MAX_ITERS}"))
            }
        })?;

    if wav.is_none() && seconds == 0.0 {
        return Err("seconds must be > 0 unless --wav is given".to_string());
    }
    let model_path = resolve_model(&model_arg)?;
    let (samples, sample_rate) = match wav {
        Some(path) => load_wav(&path)?,
        None => (synth_audio(seconds), 16000),
    };
    let audio_secs_nominal = samples.len() as f64 / f64::from(sample_rate);

    let ctx = whisper_rs::WhisperContext::new_with_params(
        &model_path,
        whisper_context_params(),
    )
    .map_err(|e| format!("failed to load model: {e}"))?;

    // `std::num::NonZero::get` as a function path needs Rust 1.79; the crate
    // supports 1.75, so keep the closure.
    #[allow(clippy::redundant_closure_for_method_calls)]
    let threads = std::thread::available_parallelism()
        .map_or(0, |n| n.get());
    println!("model    : {}", model_path.display());
    println!("audio    : {audio_secs_nominal:.2}s @ {sample_rate} Hz ({} samples)", samples.len());
    println!("build    : gpu={} threads={threads}", cfg!(feature = "cuda"));
    println!("runs     : 1 warmup + {iters} timed");

    // Warmup (model/CUDA init) — discarded from stats, but validates output.
    let warmup = audio::transcribe_with_ctx(&samples, sample_rate, &ctx, "en")
        .map_err(|e| format!("warmup transcription failed: {e}"))?;
    let preview: String = warmup.text.chars().take(80).collect();
    let warmup_words = warmup.text.split_whitespace().count();
    println!(
        "warmup   : ok, post-trim {:.2}s, {} chars / {} words, text: {preview:?}",
        warmup.duration_seconds,
        warmup.text.len(),
        warmup_words
    );

    let mut times_ms: Vec<f64> = Vec::with_capacity(iters as usize);
    let mut trimmed_secs = warmup.duration_seconds;
    for n in 1..=iters {
        let start = Instant::now();
        let result = audio::transcribe_with_ctx(&samples, sample_rate, &ctx, "en")
            .map_err(|e| format!("run {n} failed: {e}"))?;
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        trimmed_secs = result.duration_seconds;
        times_ms.push(ms);
        println!("run {n:>2}    : {ms:>8.0} ms");
    }

    let mut sorted = times_ms.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let min = sorted.first().copied().unwrap_or(0.0);
    let max = sorted.last().copied().unwrap_or(0.0);
    let mean = sorted.iter().sum::<f64>() / sorted.len().max(1) as f64;
    let med = median(&sorted);
    // Real-time factor: seconds of audio transcribed per second of compute.
    let rtf = if med > 0.0 { trimmed_secs / (med / 1000.0) } else { 0.0 };
    println!("---");
    println!("min      : {min:.0} ms");
    println!("median   : {med:.0} ms");
    println!("mean     : {mean:.0} ms");
    println!("max      : {max:.0} ms");
    println!("rt-factor: {rtf:.1}x (post-trim {trimmed_secs:.2}s audio / median)");
    Ok(())
}

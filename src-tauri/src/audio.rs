use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::HeapRb;
use rubato::{
    Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction,
};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager};

static STOP_RECORDING: AtomicBool = AtomicBool::new(false);
/// Set to true to cancel an in-flight transcription.
static CANCEL_TRANSCRIPTION: AtomicBool = AtomicBool::new(false);
/// Generation counter: incremented on each recording start. Prevents stale
/// channels from stopping a newer recording if two somehow overlap.
static RECORDING_GEN: AtomicU64 = AtomicU64::new(0);
static STOP_TX: Mutex<Option<(u64, Sender<()>)>> = Mutex::new(None);

pub fn request_stop_recording() {
    STOP_RECORDING.store(true, Ordering::SeqCst);
    if let Ok(guard) = STOP_TX.lock() {
        if let Some((_gen, tx)) = guard.as_ref() {
            let _ = tx.send(());
        }
    }
}

/// Cancel an in-flight transcription (no-op if not transcribing).
pub fn request_cancel_transcription() {
    CANCEL_TRANSCRIPTION.store(true, Ordering::SeqCst);
}

/// Clear the stop flag so the next recording starts fresh.
/// Called by `RecordingGuard::acquire` to prevent stale __`STOPPED_EARLY`__.
pub fn reset_stop_flag() {
    STOP_RECORDING.store(false, Ordering::SeqCst);
    CANCEL_TRANSCRIPTION.store(false, Ordering::SeqCst);
}

pub fn record_audio(
    app: &tauri::AppHandle,
    max_recording_seconds: u32,
    microphone_id: Option<&str>,
) -> Result<(Vec<f32>, u32), String> {
    // If the user released the key before we started (e.g. during the
    // 200 ms React-mount delay in do_recording), honor the stop
    // instead of resetting it and recording forever.
    // NOTE: RecordingGuard::acquire already calls reset_stop_flag(),
    // so we only read here — no swap needed (avoids double-reset race).
    let already_stopped = STOP_RECORDING.load(Ordering::SeqCst);

    let gen = RECORDING_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let (tx, rx) = mpsc::channel();
    if let Ok(mut guard) = STOP_TX.lock() {
        *guard = Some((gen, tx));
    }

    let host = cpal::default_host();
    let device = match microphone_id {
        Some(id) if !id.is_empty() => {
            let mut devices = host
                .input_devices()
                .map_err(|e| format!("Failed to enumerate microphones: {e}"))?;
            if let Some(d) = devices.find(|d| d.name().is_ok_and(|n| n == id)) {
                d
            } else {
                // Stale saved id (device unplugged, or hidden by list
                // curation): fall back to default instead of failing.
                tracing::warn!(
                    "Selected microphone '{id}' not found. Falling back to default input."
                );
                host.default_input_device().ok_or(
                    "No microphone found. Please connect an audio input device and try again.",
                )?
            }
        }
        _ => host
            .default_input_device()
            .ok_or("No microphone found. Please connect an audio input device and try again.")?,
    };

    let config = device
        .default_input_config()
        .map_err(|e| format!("Config error: {e}"))?;

    let sample_rate = config.sample_rate().0;
    let channels = config.channels() as usize;
    let sample_format = config.sample_format();
    let stream_config: cpal::StreamConfig = config.into();

    // ── Lock-free SPSC ring buffer (R9) ────────────────────────────────
    // Sized for ~5 s of mono audio at the device's sample rate; well above
    // the 80 ms drainer interval so the audio callback never blocks on a
    // full buffer.
    let rb_capacity = (sample_rate as usize * 5).max(48_000);
    let rb = HeapRb::<f32>::new(rb_capacity);
    let (mut producer, mut consumer) = rb.split();

    let stream = match sample_format {
        cpal::SampleFormat::F32 => device
            .build_input_stream(
                &stream_config,
                move |data: &[f32], _: &cpal::InputCallbackInfo| {
                    for frame in data.chunks(channels) {
                        let _ = producer.try_push(frame[0]);
                    }
                },
                |err| tracing::warn!("Audio stream error: {}", err),
                None,
            )
            .map_err(|e| format!("Stream error: {e}"))?,
        cpal::SampleFormat::I16 => device
            .build_input_stream(
                &stream_config,
                move |data: &[i16], _: &cpal::InputCallbackInfo| {
                    for frame in data.chunks(channels) {
                        let s = f32::from(frame[0]) / f32::from(i16::MAX);
                        let _ = producer.try_push(s);
                    }
                },
                |err| tracing::warn!("Audio stream error: {}", err),
                None,
            )
            .map_err(|e| format!("Stream error: {e}"))?,
        cpal::SampleFormat::U16 => device
            .build_input_stream(
                &stream_config,
                move |data: &[u16], _: &cpal::InputCallbackInfo| {
                    for frame in data.chunks(channels) {
                        let s = (f32::from(frame[0]) / f32::from(u16::MAX)) * 2.0 - 1.0;
                        let _ = producer.try_push(s);
                    }
                },
                |err| tracing::warn!("Audio stream error: {}", err),
                None,
            )
            .map_err(|e| format!("Stream error: {e}"))?,
        fmt => return Err(format!("Unsupported audio sample format: {fmt:?}")),
    };

    stream.play().map_err(|e| format!("Play error: {e}"))?;

    // Graceful early exit: user released key before recording started.
    if already_stopped {
        drop(stream);
        app.emit("amplitude", 0.0).ok();
        if let Ok(mut guard) = STOP_TX.lock() {
            if let Some((stored_gen, _)) = guard.as_ref() {
                if *stored_gen == gen {
                    *guard = None;
                }
            }
        }
        return Err("__STOPPED_EARLY__".to_string());
    }

    // ── Drainer thread: pops samples lock-free, accumulates the full
    //    recording, and emits amplitude events with 5 s rolling auto-gain.
    let app_clone = app.clone();
    let drainer_handle = std::thread::spawn(move || -> Vec<f32> {
        const WINDOW: Duration = Duration::from_secs(5);
        const NOISE_FLOOR: f32 = 0.02;
        const CHUNK_SAMPLES: usize = 4096;

        let mut full_buffer: Vec<f32> = Vec::with_capacity(16 * CHUNK_SAMPLES);
        let mut scratch = vec![0.0f32; CHUNK_SAMPLES];
        let mut peak_history: VecDeque<(Instant, f32)> = VecDeque::new();

        loop {
            std::thread::sleep(Duration::from_millis(80));

            // Drain everything currently available in the ring buffer.
            let mut chunk_for_rms: Vec<f32> = Vec::new();
            loop {
                let n = consumer.pop_slice(&mut scratch);
                if n == 0 {
                    break;
                }
                full_buffer.extend_from_slice(&scratch[..n]);
                chunk_for_rms.extend_from_slice(&scratch[..n]);
            }

            if !chunk_for_rms.is_empty() {
                let rms = (chunk_for_rms.iter().map(|s| s * s).sum::<f32>()
                    / chunk_for_rms.len() as f32)
                    .sqrt();

                let now = Instant::now();
                peak_history.push_back((now, rms));
                while let Some(&(t, _)) = peak_history.front() {
                    if now.duration_since(t) > WINDOW {
                        peak_history.pop_front();
                    } else {
                        break;
                    }
                }

                let reference = peak_history
                    .iter()
                    .map(|(_, v)| *v)
                    .fold(0.0_f32, f32::max)
                    .max(NOISE_FLOOR);
                let normalized = (rms / reference).min(1.0);
                // Emit only to the overlay window — the main window is usually hidden.
                if let Some(overlay) = app_clone.get_webview_window("voiceflow-overlay") {
                    let _ = overlay.emit("amplitude", normalized);
                }
            }

            if STOP_RECORDING.load(Ordering::SeqCst) && consumer.is_empty() {
                break;
            }
        }

        full_buffer
    });

    // ── Control loop ──────────────────────────────────────────────────
    // Use recv_timeout instead of sleep-polling to reduce wasted CPU wakeups.
    // Also drives the tray title timer (`● MM:SS`) so the bar/taskbar mirrors
    // the recording state; cleared when the loop exits.
    let cap = Duration::from_secs(u64::from(max_recording_seconds));
    let start = Instant::now();
    let mut last_shown_secs = u64::MAX;
    while start.elapsed() < cap {
        let elapsed_secs = start.elapsed().as_secs();
        if elapsed_secs != last_shown_secs {
            last_shown_secs = elapsed_secs;
            crate::tray::set_title(
                app,
                Some(&format!("● {:02}:{:02}", elapsed_secs / 60, elapsed_secs % 60)),
            );
        }
        let remaining = cap.saturating_sub(start.elapsed());
        let timeout = remaining.min(Duration::from_millis(200));
        match rx.recv_timeout(timeout) {
            // Stop requested, or the sender went away: either way, finish.
            Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
    crate::tray::set_title(app, None);

    // Stopping the stream guarantees no more pushes; signal drainer to exit.
    STOP_RECORDING.store(true, Ordering::SeqCst);
    drop(stream);
    app.emit("amplitude", 0.0).ok();

    // Clear the stop sender so future recordings get a fresh channel.
    // Only clear if this is still the current generation (not a newer recording).
    if let Ok(mut guard) = STOP_TX.lock() {
        if let Some((stored_gen, _)) = guard.as_ref() {
            if *stored_gen == gen {
                *guard = None;
            }
        }
    }

    let audio_data = drainer_handle
        .join()
        .map_err(|_| "Audio drainer thread panicked".to_string())?;

    if audio_data.len() < (sample_rate as usize * 3 / 10) {
        return Err("Recording too short".to_string());
    }

    Ok((audio_data, sample_rate))
}

#[derive(serde::Serialize, Clone, Debug)]
pub struct TranscriptionResult {
    pub text: String,
    pub duration_seconds: f64,
}

pub fn transcribe_with_ctx(
    audio_data: &[f32],
    sample_rate: u32,
    ctx: &whisper_rs::WhisperContext,
    language: &str,
) -> Result<TranscriptionResult, String> {
    use whisper_rs::{FullParams, SamplingStrategy};

    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of:1 });
    if language == "auto" {
        params.set_language(None);
    } else {
        params.set_language(Some(language));
    }
    params.set_print_special(false);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_timestamps(false);

    // ── Performance optimizations ─────────────────────────────────
    // Use all available CPU cores (whisper.cpp defaults to 4).
    let n_threads = std::thread::available_parallelism()
        .ok()
        .and_then(|n| i32::try_from(n.get()).ok())
        .unwrap_or(4);
    params.set_n_threads(n_threads);
    // For typical voice recordings (<60 s) a single segment avoids
    // redundant encoder passes at segment boundaries.
    params.set_single_segment(true);
    // No cross-call context (each recording is independent).
    params.set_no_context(true);
    // Skip token-level timestamps — saves ~10% compute.
    params.set_token_timestamps(false);

    tracing::info!(n_threads, language, "whisper: using {} threads", n_threads);

    let mut state = ctx.create_state().map_err(|e| format!("State error: {e}"))?;

    let resample_start = std::time::Instant::now();
    let samples_16k = if sample_rate == 16000 {
        audio_data.to_vec()
    } else {
        resample(audio_data, sample_rate, 16000)
    };
    if CANCEL_TRANSCRIPTION.load(Ordering::SeqCst) {
        return Err("Transcription cancelled".to_string());
    }
    let resample_ms = resample_start.elapsed().as_millis();

    // Trim silence before paying for encoder compute.
    let trim_start = std::time::Instant::now();
    let trimmed = trim_silence(&samples_16k, 16000, -40.0, 30);
    if CANCEL_TRANSCRIPTION.load(Ordering::SeqCst) {
        return Err("Transcription cancelled".to_string());
    }
    let trim_ms = trim_start.elapsed().as_millis();
    let trimmed_secs = samples_16k.len().saturating_sub(trimmed.len()) as f64 / 16000.0;
    let audio_secs = trimmed.len() as f64 / 16000.0;
    tracing::info!(
        resample_ms, trim_ms, trimmed_secs, audio_secs,
        "whisper: resample {}ms, trim {}ms (removed {:.2}s), final {:.1}s",
        resample_ms, trim_ms, trimmed_secs, audio_secs
    );

    let infer_start = std::time::Instant::now();
    state
        .full(params, &trimmed)
        .map_err(|e| format!("Transcription error: {e}"))?;
    let infer_ms = infer_start.elapsed().as_millis();
    tracing::info!(infer_ms, "whisper: inference took {}ms", infer_ms);

    let num_segments = state.full_n_segments();

    let mut text = String::new();
    for i in 0..num_segments {
        let segment = state
            .get_segment(i)
            .ok_or_else(|| format!("Segment {i} out of bounds"))?;
        let segment_text = segment
            .to_str_lossy()
            .map_err(|e| format!("Text error: {e}"))?;
        text.push_str(&segment_text);
        text.push(' ');
    }

    Ok(TranscriptionResult {
        text: text.trim().to_string(),
        duration_seconds: audio_secs,
    })
}

/// Anti-aliased resample using rubato (Sinc interpolation with a low-pass
/// filter). Falls back to a fast linear interpolator if rubato fails to
/// construct or process the buffer. Uses fixed-size chunks to keep memory
/// usage bounded regardless of recording length.
fn resample(input: &[f32], from_rate: u32, to_rate: u32) -> Vec<f32> {
    if from_rate == to_rate || input.is_empty() {
        return input.to_vec();
    }

    let params = SincInterpolationParameters {
        sinc_len: 64,
        f_cutoff: 0.95,
        interpolation: SincInterpolationType::Linear,
        oversampling_factor: 128,
        window: WindowFunction::BlackmanHarris2,
    };

    // Use a fixed chunk size (~1 s at 48 kHz) so memory usage stays bounded.
    let chunk_size = from_rate as usize; // ~1 second of audio per chunk
    let ratio = f64::from(to_rate) / f64::from(from_rate);

    let resampler = SincFixedIn::<f32>::new(ratio, 2.0, params, chunk_size, 1);

    if let Ok(mut resampler) = resampler {
        let estimated_output = (input.len() as f64 * ratio * 1.1) as usize;
        let mut output = Vec::with_capacity(estimated_output);
        let mut offset = 0;
        let mut success = true;

        while offset < input.len() {
            let end = (offset + chunk_size).min(input.len());
            let chunk = &input[offset..end];

            // If the last chunk is shorter than chunk_size, pad with zeros.
            let padded: Vec<f32>;
            let slice = if chunk.len() < chunk_size {
                padded = {
                    let mut v = chunk.to_vec();
                    v.resize(chunk_size, 0.0);
                    v
                };
                &padded[..]
            } else {
                chunk
            };

            let waves_in = [slice];
            if let Ok(mut waves_out) = resampler.process(&waves_in, None) {
                if let Some(channel) = waves_out.pop() {
                    output.extend_from_slice(&channel);
                }
            } else {
                success = false;
                break;
            }
            offset += chunk_size;
        }

        if success {
            // Trim any padding-induced silence at the end.
            let expected_len = (input.len() as f64 * ratio).ceil() as usize;
            output.truncate(expected_len);
            return output;
        }
    }

    tracing::warn!(
        from_rate,
        to_rate,
        "rubato resample failed, falling back to linear"
    );
    resample_linear(input, from_rate, to_rate)
}

fn resample_linear(input: &[f32], from_rate: u32, to_rate: u32) -> Vec<f32> {
    let ratio = f64::from(from_rate) / f64::from(to_rate);
    let output_len = (input.len() as f64 / ratio) as usize;
    let mut output = Vec::with_capacity(output_len);
    for i in 0..output_len {
        let src_pos = i as f64 * ratio;
        let idx = src_pos as usize;
        let frac = (src_pos - idx as f64) as f32;
        if idx + 1 < input.len() {
            output.push(input[idx] * (1.0 - frac) + input[idx + 1] * frac);
        } else if idx < input.len() {
            output.push(input[idx]);
        }
    }
    output
}

/// Trim leading and trailing silence using a simple energy gate.
/// `frame_ms` is the analysis window length; `threshold_db` is the
/// RMS level below which a frame is considered silent (-40 dB is
/// roughly 1% of full-scale, suitable for speech).
/// Uses a single pass to find first and last active frame.
fn trim_silence(samples: &[f32], sample_rate: u32, threshold_db: f32, frame_ms: usize) -> Vec<f32> {
    if samples.is_empty() {
        return Vec::new();
    }
    let frame_samples = (sample_rate as usize * frame_ms) / 1000;
    if frame_samples == 0 || samples.len() < frame_samples {
        return samples.to_vec();
    }

    let threshold = 10f32.powf(threshold_db / 20.0);
    let num_frames = samples.len() / frame_samples;

    let mut first_active = None;
    let mut last_active = None;

    for i in 0..num_frames {
        let start = i * frame_samples;
        let chunk = &samples[start..start + frame_samples];
        let rms = (chunk.iter().map(|s| s * s).sum::<f32>() / chunk.len() as f32).sqrt();
        if rms >= threshold {
            if first_active.is_none() {
                first_active = Some(i);
            }
            last_active = Some(i);
        }
    }

    let first = first_active.unwrap_or(0);
    let last = last_active.unwrap_or(num_frames.saturating_sub(1));

    let start = first * frame_samples;
    let end = ((last + 1) * frame_samples).min(samples.len());

    samples[start..end].to_vec()
}

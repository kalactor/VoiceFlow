import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { AlertCircle, Check, Mic, Square } from "lucide-react";

type OverlayState = "idle" | "recording" | "transcribing" | "done" | "error";

interface TranscriptionStats {
  words: number;
  durationSeconds: number;
}

interface PillConfig {
  dot: boolean;
  timer: boolean;
  waveform: boolean;
  mic: boolean;
  appIcon: boolean;
}

const DEFAULT_PILL: PillConfig = {
  dot: false,
  timer: true,
  waveform: true,
  mic: false,
  appIcon: false,
};

function formatTimer(seconds: number): string {
  const m = Math.floor(seconds / 60);
  const s = seconds % 60;
  return `${m.toString().padStart(2, "0")}:${s.toString().padStart(2, "0")}`;
}

function playCompletionSound() {
  try {
    const ctx = new AudioContext();
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.connect(gain);
    gain.connect(ctx.destination);
    osc.type = "sine";
    osc.frequency.setValueAtTime(523.25, ctx.currentTime);
    osc.frequency.exponentialRampToValueAtTime(1046.5, ctx.currentTime + 0.1);
    gain.gain.setValueAtTime(0.12, ctx.currentTime);
    gain.gain.exponentialRampToValueAtTime(0.001, ctx.currentTime + 0.25);
    osc.start(ctx.currentTime);
    osc.stop(ctx.currentTime + 0.1);
  } catch {
    // AudioContext may be suspended on some systems — ignore silently.
  }
}

// Per-bar response curves, so the seven bars react differently instead of
// moving as one block. Heights are plain inline styles (no animation
// library): framer-motion promotes the pill to a composited layer, and
// WebKitGTK on Wayland then fails to repaint most of it.
const WAVE_CURVES = [0.35, 0.7, 1, 0.55, 0.85, 0.45, 0.65];

function WaveformBars({ amplitude }: { amplitude: number }) {
  return (
    <div className="ov-wave" aria-hidden>
      {WAVE_CURVES.map((curve, i) => {
        const h = Math.min(1, Math.max(0.14, amplitude * (0.35 + curve)));
        return <span key={i} className="ov-wave-bar" style={{ height: `${h * 100}%` }} />;
      })}
    </div>
  );
}

function AnimatedDots() {
  return (
    <span className="ov-dots" aria-hidden>
      {[0, 1, 2].map((i) => (
        <span key={i} style={{ animationDelay: `${i * 160}ms` }} />
      ))}
    </span>
  );
}

export default function Overlay() {
  const [elapsed, setElapsed] = useState(0);
  const [state, setState] = useState<OverlayState>("idle");
  const [stats, setStats] = useState<TranscriptionStats | null>(null);
  const [errorMsg, setErrorMsg] = useState("");
  const [recordingMode, setRecordingMode] = useState<"hold" | "toggle">("hold");
  const [pill, setPill] = useState<PillConfig>(DEFAULT_PILL);
  const [amplitude, setAmplitude] = useState(0);
  const statsTimer = useRef<number | null>(null);
  // Mirror of `state` for the event handlers below: the backend emits
  // recording/transcription events twice (broadcast + targeted), so the
  // completion sound must be guarded against double-firing.
  const stateRef = useRef<OverlayState>("idle");
  stateRef.current = state;

  const goIdle = useCallback(() => {
    setStats(null);
    setErrorMsg("");
    setState("idle");
  }, []);

  const scheduleIdle = useCallback(
    (delayMs: number) => {
      if (statsTimer.current) window.clearTimeout(statsTimer.current);
      statsTimer.current = window.setTimeout(goIdle, delayMs);
    },
    [goIdle],
  );

  // Mark the document as overlay mode so the HTML/body background is
  // transparent (the window itself is transparent on platforms where the
  // compositor supports per-pixel alpha).
  useEffect(() => {
    document.documentElement.classList.add("overlay-mode");
    return () => {
      document.documentElement.classList.remove("overlay-mode");
    };
  }, []);

  useEffect(() => {
    let unlistenStarted: (() => void) | null = null;
    let unlistenFinished: (() => void) | null = null;
    let unlistenDone: (() => void) | null = null;
    let unlistenError: (() => void) | null = null;
    let unlistenAmplitude: (() => void) | null = null;
    let cancelled = false;

    const setup = async () => {
      // Note: the backend serializes Rust field names, so the icon flag
      // arrives as `app_icon` (snake_case) — map it explicitly instead of
      // spreading, or it silently falls back to the default.
      const s1 = await listen<{
        recording_mode: string;
        pill?: {
          dot?: boolean;
          timer?: boolean;
          waveform?: boolean;
          mic?: boolean;
          app_icon?: boolean;
        };
      }>("recording-started", (event) => {
        setElapsed(0);
        setStats(null);
        setErrorMsg("");
        setAmplitude(0);
        if (statsTimer.current) window.clearTimeout(statsTimer.current);
        setState("recording");
        setRecordingMode(event.payload.recording_mode === "toggle" ? "toggle" : "hold");
        const p = event.payload.pill;
        setPill({
          dot: p?.dot ?? DEFAULT_PILL.dot,
          timer: p?.timer ?? DEFAULT_PILL.timer,
          waveform: p?.waveform ?? DEFAULT_PILL.waveform,
          mic: p?.mic ?? DEFAULT_PILL.mic,
          appIcon: p?.app_icon ?? DEFAULT_PILL.appIcon,
        });
      });
      if (cancelled) {
        s1();
        return;
      }
      unlistenStarted = s1;

      const sAmp = await listen<number>("amplitude", (event) => {
        setAmplitude(event.payload);
      });
      if (cancelled) {
        sAmp();
        return;
      }
      unlistenAmplitude = sAmp;

      const s2 = await listen("recording-finished", () => {
        setState("transcribing");
        setAmplitude(0);
      });
      if (cancelled) {
        s2();
        return;
      }
      unlistenFinished = s2;

      const s3 = await listen<{ text: string; duration_seconds: number; word_count: number }>(
        "transcription-done",
        (event) => {
          // Ignore the duplicate emission (broadcast + targeted) so the
          // completion sound and stats play exactly once per transcription.
          if (stateRef.current === "done") return;
          const { text, duration_seconds, word_count } = event.payload;
          const words = text.trim().split(/\s+/).filter(Boolean).length || word_count;
          setStats({ words, durationSeconds: duration_seconds });
          setState("done");
          playCompletionSound();
          scheduleIdle(1200);
        },
      );
      if (cancelled) {
        s3();
        return;
      }
      unlistenDone = s3;

      const s4 = await listen<string>("recording-error", (event) => {
        if (stateRef.current === "error") return;
        setErrorMsg(event.payload || "Recording failed");
        setAmplitude(0);
        setState("error");
        // The backend hides the window shortly after emitting; reset locally
        // in case this surface stays visible (e.g. paste degraded notice).
        scheduleIdle(2200);
      });
      if (cancelled) {
        s4();
        return;
      }
      unlistenError = s4;

      // Tell the backend the overlay is mounted and listening. Recording
      // waits for this handshake before showing the window, so the first
      // recording never flashes an empty/stale surface.
      try {
        await invoke("overlay_ready");
      } catch {
        // Command only exists on the desktop backend; harmless in a plain
        // browser preview.
      }
    };
    setup();

    return () => {
      cancelled = true;
      unlistenStarted?.();
      unlistenFinished?.();
      unlistenDone?.();
      unlistenError?.();
      unlistenAmplitude?.();
      if (statsTimer.current) window.clearTimeout(statsTimer.current);
    };
  }, [scheduleIdle]);

  useEffect(() => {
    if (state !== "recording") return;
    const id = window.setInterval(() => setElapsed((t) => t + 1), 1000);
    return () => window.clearInterval(id);
  }, [state]);

  const isTranscribing = state === "transcribing";
  const isDone = state === "done";
  const isError = state === "error";
  const isToggle = recordingMode === "toggle";
  // Pill customization from Settings → Overlay. If the user hid everything,
  // fall back to the recording dot so the pill never renders empty.
  const pillVisible = pill.dot || pill.timer || pill.waveform || pill.mic || pill.appIcon;
  const showDot = pill.dot || !pillVisible;
  const pillLeft = pill.appIcon || showDot || pill.timer;
  const pillRight = pill.waveform || pill.mic;

  if (state === "idle") {
    return <div className="ov-root" />;
  }

  return (
    <div className="ov-root">
      <div className="ov-pill" data-state={state} role="status" aria-live="polite">
        {isError ? (
          <>
            <AlertCircle size={16} strokeWidth={2.4} className="ov-error-icon" />
            <span className="ov-error-text" title={errorMsg}>
              {errorMsg}
            </span>
          </>
        ) : isDone ? (
          <>
            <Check size={17} strokeWidth={2.6} className="ov-success-icon" />
            {stats && (
              <span className="ov-done-text">
                {stats.words} {stats.words === 1 ? "word" : "words"}
                <span className="ov-sep">·</span>
                {stats.durationSeconds.toFixed(1)}s
              </span>
            )}
          </>
        ) : isTranscribing ? (
          <>
            <span className="ov-spinner" aria-hidden />
            <span className="ov-label">Transcribing</span>
            <AnimatedDots />
          </>
        ) : (
          <>
            {pill.appIcon && (
              <img src="icon-32.png" alt="" draggable={false} className="ov-app-icon" />
            )}
            {isToggle ? (
              <span className="ov-stop" aria-hidden>
                <Square size={8} fill="currentColor" strokeWidth={0} />
              </span>
            ) : (
              showDot && <span className="ov-dot" aria-hidden />
            )}

            {pill.timer && <span className="ov-timer">{formatTimer(elapsed)}</span>}

            {pillLeft && pillRight && !isToggle && <span className="ov-divider" />}

            {isToggle ? (
              <span className="ov-toggle-hint">tap to stop</span>
            ) : (
              pill.waveform && <WaveformBars amplitude={amplitude} />
            )}

            {pill.mic && <Mic size={12} strokeWidth={2} className="ov-mic" />}
          </>
        )}
      </div>
    </div>
  );
}

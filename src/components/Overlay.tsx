import { useCallback, useEffect, useRef, useState } from "react";
import { motion, AnimatePresence } from "framer-motion";
import { listen } from "@tauri-apps/api/event";
import { CheckCircle2, Square, Mic, AlertCircle } from "lucide-react";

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

function WaveformBars({ amplitude }: { amplitude: number }) {
  // Seven bars with per-bar response curves; fill uses the app accent token
  // so the pill matches the Settings window in any theme.
  const response = [0.35, 0.7, 1, 0.55, 0.85, 0.45, 0.65];
  return (
    <div className="flex items-center gap-[2px] h-[18px] w-[35px]" aria-hidden>
      {response.map((curve, i) => {
        const h = Math.min(1, Math.max(0.12, amplitude * (0.35 + curve)));
        return (
          <motion.div
            key={i}
            className="w-[3px] rounded-full"
            style={{ background: "var(--accent)" }}
            animate={{ height: `${h * 100}%`, opacity: 0.45 + amplitude * 0.55 }}
            transition={{ duration: 0.15, ease: "easeOut" }}
          />
        );
      })}
    </div>
  );
}

function AnimatedDots() {
  return (
    <span className="inline-flex gap-[2px]" aria-hidden>
      {[0, 1, 2].map((i) => (
        <motion.span
          key={i}
          className="w-[3px] h-[3px] rounded-full"
          style={{ background: "var(--text-muted)" }}
          animate={{ opacity: [0.25, 1, 0.25] }}
          transition={{ duration: 1.2, repeat: Infinity, delay: i * 0.2, ease: "easeInOut" }}
        />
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

  // Mark the document as overlay mode so the HTML/body background is transparent.
  useEffect(() => {
    document.documentElement.classList.add("overlay-mode");
    return () => {
      document.documentElement.classList.remove("overlay-mode");
    };
  }, []);

  useEffect(() => {
    const applyTheme = (t: string) => {
      const theme = t || "system";
      document.documentElement.dataset.theme = theme;
      document.documentElement.style.colorScheme = theme === "system" ? "light dark" : theme;
    };
    // Apply persisted theme on mount.
    applyTheme(localStorage.getItem("voiceflow-theme") || "system");
    // Listen for theme changes from the main window.
    let unlisten: (() => void) | null = null;
    let cancelled = false;
    listen<{ theme: string }>("theme-changed", (event) => {
      applyTheme(event.payload.theme);
    }).then((fn) => {
      if (cancelled) fn();
      else unlisten = fn;
    });
    return () => {
      cancelled = true;
      unlisten?.();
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
        // The backend parks the window off-screen shortly after emitting;
        // reset locally in case this surface stays visible.
        scheduleIdle(2200);
      });
      if (cancelled) {
        s4();
        return;
      }
      unlistenError = s4;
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
  // Dot-only pill (everything off, or only the dot on) renders as a perfect
  // 44px circle instead of a stretched oval — but only while recording.
  // Transcribing/done/error states need the full pill width for their text.
  const dotOnly =
    state === "recording" &&
    !isToggle &&
    showDot &&
    !pill.timer &&
    !pill.waveform &&
    !pill.mic &&
    !pill.appIcon;
  return (
    <div
      className="w-full h-full flex items-center justify-center select-none"
      style={{ background: "transparent" }}
    >
      <AnimatePresence mode="wait">
        {state !== "idle" && (
          <motion.div
            key={
              isDone ? "done" : isError ? "error" : isTranscribing ? "transcribing" : "recording"
            }
            role="status"
            aria-live="polite"
            initial={{ opacity: 0, y: 10, scale: 0.92 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: -6, scale: 0.96 }}
            transition={{ duration: 0.25, ease: [0.32, 0.72, 0, 1] }}
            className={`glass-overlay-capsule h-[44px] rounded-full flex items-center cursor-grab active:cursor-grabbing ${
              dotOnly ? "w-[44px] justify-center px-0" : "gap-2 px-3"
            }`}
            data-tauri-drag-region
            title="Drag to move"
          >
            {isError ? (
              <>
                <AlertCircle size={17} strokeWidth={2.5} style={{ color: "var(--danger)" }} />
                <span
                  className="text-[12px] font-medium truncate max-w-[118px]"
                  style={{ color: "var(--danger)" }}
                  title={errorMsg}
                >
                  {errorMsg}
                </span>
              </>
            ) : isDone ? (
              <>
                <motion.span
                  initial={{ scale: 0.4 }}
                  animate={{ scale: 1 }}
                  transition={{ type: "spring", stiffness: 500, damping: 22 }}
                >
                  <CheckCircle2 size={19} strokeWidth={2.5} style={{ color: "var(--success)" }} />
                </motion.span>
                {stats && (
                  <span
                    className="text-[13px] font-medium tabular-nums whitespace-nowrap"
                    style={{ color: "var(--text-primary)" }}
                  >
                    {stats.words} {stats.words === 1 ? "word" : "words"}
                    <span className="mx-1.5" style={{ color: "var(--text-faint)" }}>
                      ·
                    </span>
                    {stats.durationSeconds.toFixed(1)}s
                  </span>
                )}
              </>
            ) : isTranscribing ? (
              <>
                <motion.span
                  className="inline-block w-[16px] h-[16px] rounded-full border-2"
                  style={{ borderColor: "var(--accent-medium)", borderTopColor: "var(--accent)" }}
                  animate={{ rotate: 360 }}
                  transition={{ duration: 0.9, repeat: Infinity, ease: "linear" }}
                />
                <span
                  className="text-[13px] font-medium tracking-wide whitespace-nowrap"
                  style={{ color: "var(--text-primary)" }}
                >
                  Transcribing
                </span>
                <AnimatedDots />
              </>
            ) : (
              <>
                {pill.appIcon && (
                  <img
                    src="icon-32.png"
                    alt=""
                    draggable={false}
                    className="w-[24px] h-[24px] rounded-[6px] shrink-0"
                  />
                )}
                {isToggle ? (
                  <motion.div
                    className="w-[18px] h-[18px] rounded-full flex items-center justify-center"
                    style={{ background: "var(--danger-soft)" }}
                    animate={{ scale: [1, 1.15, 1] }}
                    transition={{ duration: 1.2, repeat: Infinity, ease: "easeInOut" }}
                  >
                    <Square size={9} style={{ fill: "var(--danger)", stroke: "var(--danger)" }} />
                  </motion.div>
                ) : (
                  showDot && (
                    <span className="relative flex w-[10px] h-[10px] shrink-0">
                      <motion.span
                        className="absolute inline-flex w-full h-full rounded-full"
                        style={{ background: "var(--danger)" }}
                        animate={{ scale: [1, 2.1], opacity: [0.5, 0] }}
                        transition={{ duration: 1.4, repeat: Infinity, ease: "easeOut" }}
                      />
                      <motion.span
                        className="relative inline-flex w-[10px] h-[10px] rounded-full"
                        style={{
                          background: "var(--danger)",
                          boxShadow: "0 0 8px rgba(255,69,58,0.6)",
                        }}
                        animate={{ scale: [1, 1.2, 1] }}
                        transition={{ duration: 1.4, repeat: Infinity, ease: "easeInOut" }}
                      />
                    </span>
                  )
                )}

                {pill.timer && (
                  <span
                    className="text-[13px] font-semibold tabular-nums tracking-wide whitespace-nowrap"
                    style={{ color: "var(--text-primary)" }}
                  >
                    {formatTimer(elapsed)}
                  </span>
                )}

                {pillLeft && pillRight && !isToggle && (
                  <div className="w-px h-3.5" style={{ background: "var(--border-subtle)" }} />
                )}

                {!isToggle ? (
                  pill.waveform && <WaveformBars amplitude={amplitude} />
                ) : (
                  <span className="text-[10px] font-medium" style={{ color: "var(--text-muted)" }}>
                    tap to stop
                  </span>
                )}

                {pill.mic && (
                  <Mic size={12} strokeWidth={2} style={{ color: "var(--text-faint)" }} />
                )}
              </>
            )}
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

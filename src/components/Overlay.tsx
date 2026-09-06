import { useEffect, useRef, useState } from "react";
import { motion, AnimatePresence } from "framer-motion";
import { listen } from "@tauri-apps/api/event";
import { CheckCircle2, Square, Mic } from "lucide-react";

interface TranscriptionStats {
  words: number;
  durationSeconds: number;
}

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
  return (
    <div className="flex items-center gap-[3px] h-[18px] w-[36px]" aria-hidden>
      {[0, 1, 2, 3, 4].map((i) => {
        const heights = [0.3, 1, 0.5, 0.2, 0.8];
        const h = Math.min(1, Math.max(0.15, amplitude * (0.5 + heights[i])));
        return (
          <motion.div
            key={i}
            className="w-[3px] bg-white/90 rounded-full"
            animate={{ height: `${h * 100}%`, opacity: 0.6 + amplitude * 0.4 }}
            transition={{ duration: 0.18, ease: "easeOut" }}
            style={{ height: `${h * 100}%` }}
          />
        );
      })}
    </div>
  );
}

export default function Overlay() {
  const [elapsed, setElapsed] = useState(0);
  const [state, setState] = useState<"idle" | "recording" | "transcribing" | "done">("idle");
  const [stats, setStats] = useState<TranscriptionStats | null>(null);
  const [recordingMode, setRecordingMode] = useState<"hold" | "toggle">("hold");
  const [amplitude, setAmplitude] = useState(0);
  const statsTimer = useRef<number | null>(null);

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
    let unlistenAmplitude: (() => void) | null = null;
    let cancelled = false;

    const setup = async () => {
      const s1 = await listen<{ recording_mode: string }>("recording-started", (event) => {
        setElapsed(0);
        setStats(null);
        setAmplitude(0);
        if (statsTimer.current) window.clearTimeout(statsTimer.current);
        setState("recording");
        setRecordingMode(event.payload.recording_mode === "toggle" ? "toggle" : "hold");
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
          const { text, duration_seconds, word_count } = event.payload;
          const words = text.trim().split(/\s+/).filter(Boolean).length || word_count;
          setStats({ words, durationSeconds: duration_seconds });
          setState("done");
          playCompletionSound();
          if (statsTimer.current) window.clearTimeout(statsTimer.current);
          statsTimer.current = window.setTimeout(() => {
            setStats(null);
            setState("idle");
          }, 1200);
        }
      );
      if (cancelled) {
        s3();
        return;
      }
      unlistenDone = s3;
    };
    setup();

    return () => {
      cancelled = true;
      unlistenStarted?.();
      unlistenFinished?.();
      unlistenDone?.();
      unlistenAmplitude?.();
      if (statsTimer.current) window.clearTimeout(statsTimer.current);
    };
  }, []);

  useEffect(() => {
    if (state !== "recording") return;
    const id = window.setInterval(() => setElapsed((t) => t + 1), 1000);
    return () => window.clearInterval(id);
  }, [state]);

  const isTranscribing = state === "transcribing";
  const isDone = state === "done";
  const isToggle = recordingMode === "toggle";

  return (
    <div className="w-full h-full flex items-center justify-center select-none" style={{ background: "transparent" }}>
      <AnimatePresence mode="wait">
        {state !== "idle" && (
          <motion.div
            key={isDone ? "done" : isTranscribing ? "transcribing" : "recording"}
            initial={{ opacity: 0, y: 8, scale: 0.95 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: -4, scale: 0.97 }}
            transition={{ duration: 0.22, ease: [0.32, 0.72, 0, 1] }}
            className="glass-dark-capsule h-[44px] rounded-full flex items-center gap-3 px-5"
          >
            {isDone ? (
              <>
                <CheckCircle2
                  size={20}
                  strokeWidth={2.5}
                  style={{ color: "#32d74b" }}
                />
                {stats && (
                  <span className="text-[13px] font-medium text-white/95 tabular-nums">
                    {stats.words} {stats.words === 1 ? "word" : "words"}
                    <span className="mx-1.5 text-white/40">·</span>
                    {stats.durationSeconds.toFixed(1)}s
                  </span>
                )}
              </>
            ) : isTranscribing ? (
              <>
                <motion.span
                  className="inline-block w-[18px] h-[18px] rounded-full border-2 border-[#0a84ff] border-t-transparent"
                  animate={{ rotate: 360 }}
                  transition={{ duration: 0.9, repeat: Infinity, ease: "linear" }}
                />
                <span className="text-[13px] font-medium text-white/95 tracking-wide">
                  Transcribing…
                </span>
              </>
            ) : (
              <>
                {isToggle ? (
                  <motion.div
                    className="w-[18px] h-[18px] rounded-full flex items-center justify-center"
                    style={{ background: "rgba(255, 69, 58, 0.25)" }}
                    animate={{ scale: [1, 1.15, 1] }}
                    transition={{ duration: 1.2, repeat: Infinity, ease: "easeInOut" }}
                  >
                    <Square size={9} fill="#ff453a" stroke="#ff453a" />
                  </motion.div>
                ) : (
                  <motion.div
                    className="w-[10px] h-[10px] rounded-full"
                    style={{
                      background: "#ff453a",
                      boxShadow: "0 0 8px rgba(255,69,58,0.6)",
                    }}
                    animate={{ scale: [1, 1.25, 1], opacity: [1, 0.7, 1] }}
                    transition={{ duration: 1.2, repeat: Infinity, ease: "easeInOut" }}
                  />
                )}

                <span className="text-[13px] font-medium text-white tabular-nums tracking-wide">
                  {formatTimer(elapsed)}
                </span>

                <div className="w-px h-3 bg-white/15" />

                {!isToggle ? (
                  <WaveformBars amplitude={amplitude} />
                ) : (
                  <span className="text-[10px] text-white/40 font-medium">
                    tap to stop
                  </span>
                )}

                <Mic
                  size={12}
                  className="text-white/30"
                  strokeWidth={1.75}
                />
              </>
            )}
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

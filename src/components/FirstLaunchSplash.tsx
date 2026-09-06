import { useEffect, useRef, useCallback, useState } from "react";
import { motion, AnimatePresence } from "framer-motion";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Loader2, CheckCircle2, AlertCircle, Download } from "lucide-react";

interface DownloadPayload {
  model_size: string;
  progress: number;
  downloaded: number;
  total: number;
  retrying?: boolean;
  attempt?: number;
  max_attempts?: number;
}
interface ModelStatus {
  model_size: string;
  downloaded: boolean;
}
type Status = "downloading" | "retrying" | "done" | "error";

export default function FirstLaunchSplash({ onDismiss }: { onDismiss: () => void }) {
  const [progress, setProgress] = useState(0);
  const [downloadedMB, setDownloadedMB] = useState(0);
  const [totalMB, setTotalMB] = useState(0);
  const [status, setStatus] = useState<Status>("downloading");
  const [statusText, setStatusText] = useState("Preparing download…");
  const [visible, setVisible] = useState(true);
  const dismissedRef = useRef(false);

  const dismiss = useCallback(() => {
    if (dismissedRef.current) return;
    dismissedRef.current = true;
    setVisible(false);
    setTimeout(onDismiss, 300);
  }, [onDismiss]);

  useEffect(() => {
    let timer: number | null = null;
    const check = async () => {
      try {
        const s = await invoke<ModelStatus[]>("get_model_status");
        const b = s.find((x) => x.model_size === "base");
        if (b?.downloaded) {
          setProgress(100);
          setTotalMB(57);
          setDownloadedMB(57);
          setStatus("done");
          setStatusText("Download complete");
          if (timer) clearInterval(timer);
          setTimeout(dismiss, 1000);
        }
      } catch {
        /* retry */
      }
    };
    check();
    timer = window.setInterval(check, 1000);
    return () => {
      if (timer) clearInterval(timer);
    };
  }, [dismiss]);

  useEffect(() => {
    const fns: Array<() => void> = [];
    (async () => {
      fns.push(
        await listen<DownloadPayload>("model-download-started", (e) => {
          if (e.payload.model_size !== "base") return;
          setStatus("downloading");
          setStatusText("Downloading AI model…");
          if (e.payload.total > 0) setTotalMB(Math.round(e.payload.total / 1024 / 1024));
        }),
      );
      fns.push(
        await listen<DownloadPayload>("model-download-progress", (e) => {
          if (e.payload.model_size !== "base") return;
          setProgress(e.payload.progress);
          setDownloadedMB(Number((e.payload.downloaded / 1024 / 1024).toFixed(1)));
          if (e.payload.total > 0) setTotalMB(Number((e.payload.total / 1024 / 1024).toFixed(1)));
          if (e.payload.retrying) {
            setStatus("retrying");
            setStatusText(`Retrying… (${e.payload.attempt ?? 0}/${e.payload.max_attempts ?? 3})`);
          } else {
            setStatus("downloading");
            setStatusText("Downloading AI model…");
          }
        }),
      );
      fns.push(
        await listen<DownloadPayload>("model-download-complete", (e) => {
          if (e.payload.model_size !== "base") return;
          setProgress(100);
          setDownloadedMB(Number((e.payload.downloaded / 1024 / 1024).toFixed(1)));
          if (e.payload.total > 0) setTotalMB(Number((e.payload.total / 1024 / 1024).toFixed(1)));
          setStatus("done");
          setStatusText("Download complete");
          setTimeout(dismiss, 1000);
        }),
      );
      fns.push(
        await listen<{ model_size: string; error: string }>("model-download-error", (e) => {
          if (e.payload.model_size !== "base") return;
          setStatus("error");
          setStatusText("Download failed — you can download the model from Settings.");
          setTimeout(dismiss, 4000);
        }),
      );
    })();
    return () => fns.forEach((fn) => fn());
  }, [dismiss]);

  return (
    <AnimatePresence>
      {visible && (
        <motion.div
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.25 }}
          className="fixed inset-0 z-50 flex items-center justify-center overflow-hidden"
          style={{ background: "#09090b" }}
        >
          <div className="absolute top-[-20%] left-[-10%] w-[60%] h-[60%] bg-blue-500/6 rounded-full blur-[120px]" />
          <div className="absolute bottom-[-20%] right-[-10%] w-[70%] h-[70%] bg-blue-600/5 rounded-full blur-[140px]" />
          <motion.div
            initial={{ opacity: 0, y: 8 }}
            animate={{ opacity: 1, y: 0 }}
            transition={{ duration: 0.3, ease: "easeOut" }}
            className="relative rounded-2xl p-8 flex flex-col items-center text-center w-[400px] max-w-[92vw]"
            style={{
              background: "rgba(24, 24, 27, 0.85)",
              backdropFilter: "blur(24px)",
              WebkitBackdropFilter: "blur(24px)",
              border: "1px solid rgba(255, 255, 255, 0.08)",
              boxShadow: "0 24px 48px rgba(0, 0, 0, 0.5)",
            }}
          >
            <img
              src="icon-128.png"
              alt="VoiceFlow"
              draggable={false}
              className="w-[72px] h-[72px] rounded-[18px] mb-5 shadow-lg"
            />
            <h1 className="text-lg font-semibold text-white tracking-tight">
              Welcome to VoiceFlow
            </h1>
            <p className="text-[13px] text-zinc-400 mt-1.5 mb-6 leading-relaxed">
              Local voice dictation powered by Whisper. No audio leaves your machine.
            </p>
            <div className="w-full space-y-3">
              <div className="flex items-center justify-center gap-2 h-5">
                {status === "downloading" && (
                  <Loader2 size={13} className="animate-spin text-[#0a84ff]" />
                )}
                {status === "retrying" && <AlertCircle size={13} style={{ color: "#f59e0b" }} />}
                {status === "done" && <CheckCircle2 size={13} style={{ color: "#22c55e" }} />}
                {status === "error" && <AlertCircle size={13} style={{ color: "#ef4444" }} />}
                <p
                  className="text-[12px] font-medium"
                  style={{
                    color:
                      status === "error"
                        ? "#ef4444"
                        : status === "done"
                          ? "#22c55e"
                          : status === "retrying"
                            ? "#f59e0b"
                            : "rgba(255,255,255,0.85)",
                  }}
                >
                  {statusText}
                </p>
              </div>
              {(status === "downloading" || status === "retrying") && (
                <div className="w-full">
                  <div
                    className="h-1.5 rounded-full overflow-hidden"
                    style={{ background: "rgba(255,255,255,0.06)" }}
                  >
                    <motion.div
                      className="h-full rounded-full"
                      style={{
                        background: "linear-gradient(90deg,#0a84ff 0%,#6366f1 100%)",
                        boxShadow: "0 0 8px rgba(10,132,255,0.4)",
                      }}
                      initial={{ width: "0%" }}
                      animate={{ width: totalMB > 0 ? `${progress}%` : "60%" }}
                      transition={{ duration: 0.4, ease: "easeOut" }}
                    />
                  </div>
                  <div className="flex items-center justify-between mt-2">
                    <p className="text-[10px] text-zinc-500">
                      {totalMB > 0
                        ? `${downloadedMB} / ${totalMB} MB`
                        : `${downloadedMB} MB downloaded`}
                    </p>
                    <p
                      className="text-[10px] font-medium tabular-nums"
                      style={{ color: "#0a84ff" }}
                    >
                      {progress}%
                    </p>
                  </div>
                </div>
              )}
              {status === "done" && (
                <div className="flex justify-center">
                  <div
                    className="w-10 h-10 rounded-full flex items-center justify-center"
                    style={{ background: "rgba(34,197,94,0.15)" }}
                  >
                    <CheckCircle2 size={20} style={{ color: "#22c55e" }} strokeWidth={2.5} />
                  </div>
                </div>
              )}
              {status === "error" && (
                <p className="text-[11px] leading-relaxed text-zinc-500">
                  You can continue without the model and download it later from Settings.
                </p>
              )}
            </div>
            <div className="flex items-center gap-1.5 mt-6 text-[10px] text-zinc-600">
              <Download size={10} />
              <span>A one-time download is required for speech recognition.</span>
            </div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}

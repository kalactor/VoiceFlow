import { motion, AnimatePresence } from "framer-motion";
import { FileText, ClipboardCopy, X } from "lucide-react";

interface TranscriptToastProps {
  text: string;
  onDismiss?: () => void;
}

export default function TranscriptToast({ text, onDismiss }: TranscriptToastProps) {
  if (!text) return null;
  const snippet = text.length > 200 ? `${text.slice(0, 197)}...` : text;
  return (
    <AnimatePresence>
      <motion.div
        key="transcript-toast"
        initial={{ opacity: 0, y: 20, scale: 0.96 }}
        animate={{ opacity: 1, y: 0, scale: 1 }}
        exit={{ opacity: 0, y: 12, scale: 0.98 }}
        transition={{ duration: 0.32, ease: [0.32, 0.72, 0, 1] }}
        className="fixed bottom-5 right-5 w-[340px] glass-toast rounded-[14px] p-5 flex flex-col gap-3 no-drag"
      >
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-2">
            <FileText size={16} style={{ color: "var(--accent)" }} strokeWidth={2} />
            <h3 className="text-headline-sm text-on-surface font-semibold">
              Transcript
            </h3>
          </div>
          <button
            type="button"
            onClick={onDismiss}
            className="p-1 rounded-md transition-colors no-drag"
            style={{ color: "var(--text-muted)" }}
            onMouseEnter={(e) => { e.currentTarget.style.background = "var(--bg-surface-hover)"; }}
            onMouseLeave={(e) => { e.currentTarget.style.background = "transparent"; }}
            aria-label="Dismiss"
          >
            <X size={14} />
          </button>
        </div>
        <p className="text-body-md text-on-surface leading-relaxed">
          &ldquo;{snippet}&rdquo;
        </p>
        <div className="flex gap-4 mt-1 pt-3" style={{ borderTop: "1px solid var(--border-subtle)" }}>
          <button
            type="button"
            onClick={() => {
              navigator.clipboard?.writeText(text).catch(() => {});
              onDismiss?.();
            }}
            className="text-label-bold transition-colors no-drag"
            style={{ color: "var(--accent)" }}
            onMouseEnter={(e) => (e.currentTarget.style.opacity = "0.7")}
            onMouseLeave={(e) => (e.currentTarget.style.opacity = "1")}
          >
            <span className="inline-flex items-center gap-1.5">
              <ClipboardCopy size={11} /> Copy
            </span>
          </button>
          <button
            type="button"
            onClick={onDismiss}
            className="text-label-bold transition-colors no-drag"
            style={{ color: "var(--text-secondary)" }}
            onMouseEnter={(e) => (e.currentTarget.style.color = "var(--text-primary)")}
            onMouseLeave={(e) => (e.currentTarget.style.color = "var(--text-secondary)")}
          >
            <span className="inline-flex items-center gap-1.5">
              Dismiss
            </span>
          </button>
        </div>
      </motion.div>
    </AnimatePresence>
  );
}

import { useEffect, useState, useCallback } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Copy, Trash2, Clock, Type, Gauge, FileText, ArrowDown, Download, AlertTriangle } from "lucide-react";

interface HistoryEntry {
  id: string;
  timestamp_ms: number;
  text: string;
  duration_seconds: number;
  word_count: number;
  wpm: number;
}

interface HistoryStats {
  total_entries: number;
  total_words: number;
  total_duration_seconds: number;
  avg_wpm: number;
  best_wpm: number;
}

const PAGE_SIZE = 20;

function formatDuration(seconds: number): string {
  const h = Math.floor(seconds / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  const s = Math.floor(seconds % 60);
  if (h > 0) return `${h}h ${m}m ${s}s`;
  if (m > 0) return `${m}m ${s}s`;
  return `${s}s`;
}

function formatDate(timestampMs: number): string {
  const d = new Date(timestampMs);
  return d.toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export default function HistoryPanel() {
  const [stats, setStats] = useState<HistoryStats | null>(null);
  const [entries, setEntries] = useState<HistoryEntry[]>([]);
  const [offset, setOffset] = useState(0);
  const [hasMore, setHasMore] = useState(false);
  const [loading, setLoading] = useState(false);
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [showClearConfirm, setShowClearConfirm] = useState(false);

  const fetchStats = useCallback(async () => {
    try {
      const s = await invoke<HistoryStats>("get_history_stats");
      setStats(s);
    } catch {
      // ignore
    }
  }, []);

  const fetchEntries = useCallback(async (newOffset: number, append = false) => {
    setLoading(true);
    try {
      const res = await invoke<HistoryEntry[]>("get_history_entries", {
        limit: PAGE_SIZE,
        offset: newOffset,
      });
      setHasMore(res.length === PAGE_SIZE);
      if (append) {
        setEntries((prev) => [...prev, ...res]);
      } else {
        setEntries(res);
      }
    } finally {
      setLoading(false);
    }
  }, []);

  const refresh = useCallback(() => {
    fetchStats();
    setOffset(0);
    fetchEntries(0, false);
  }, [fetchStats, fetchEntries]);

  useEffect(() => {
    refresh();
  }, [refresh]);

  const handleCopy = async (entry: HistoryEntry) => {
    try {
      await navigator.clipboard.writeText(entry.text);
      setCopiedId(entry.id);
      setTimeout(() => setCopiedId(null), 1500);
    } catch {
      // ignore
    }
  };

  const handleDelete = async (id: string) => {
    try {
      await invoke("delete_history_entry", { id });
      refresh();
    } catch {
      // ignore
    }
  };

  const handleClearAll = () => {
    setShowClearConfirm(true);
  };

  const confirmClearAll = async () => {
    setShowClearConfirm(false);
    try {
      await invoke("clear_history");
      refresh();
    } catch {
      // ignore
    }
  };

  const downloadFile = (content: string, filename: string, mimeType: string) => {
    const blob = new Blob([content], { type: mimeType });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
    URL.revokeObjectURL(url);
  };

  const handleExportTxt = async () => {
    try {
      const content = await invoke<string>("export_history_txt");
      const date = new Date().toISOString().split("T")[0];
      downloadFile(content, `voiceflow-history-${date}.txt`, "text/plain");
    } catch {
      // ignore
    }
  };

  const handleExportCsv = async () => {
    try {
      const content = await invoke<string>("export_history_csv");
      const date = new Date().toISOString().split("T")[0];
      downloadFile(content, `voiceflow-history-${date}.csv`, "text/csv");
    } catch {
      // ignore
    }
  };

  const loadMore = () => {
    const nextOffset = offset + PAGE_SIZE;
    setOffset(nextOffset);
    fetchEntries(nextOffset, true);
  };

  const statCards = stats
    ? [
        { label: "Total Transcriptions", value: stats.total_entries, icon: FileText },
        { label: "Words Spoken", value: stats.total_words.toLocaleString(), icon: Type },
        { label: "Speaking Time", value: formatDuration(stats.total_duration_seconds), icon: Clock },
        { label: "Avg WPM", value: stats.avg_wpm.toFixed(0), icon: Gauge },
      ]
    : [];

  return (
    <div className="space-y-6">
      {/* Stats */}
      {stats && (
        <div className="grid grid-cols-2 lg:grid-cols-4 gap-4">
          {statCards.map((card) => (
            <div
              key={card.label}
              className="glass-panel rounded-xl p-4 flex flex-col gap-2 relative overflow-hidden group"
            >
              <div
                className="absolute inset-0 opacity-0 group-hover:opacity-100 transition-opacity duration-300 pointer-events-none"
                style={{
                  background: "linear-gradient(to bottom right, var(--accent-soft), transparent)",
                }}
              />
              <div className="flex justify-between items-start">
                <span className="text-[10px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-muted)" }}>
                  {card.label}
                </span>
                <card.icon size={16} style={{ color: "var(--accent)" }} />
              </div>
              <span className="text-2xl font-bold tracking-tight" style={{ color: "var(--text-primary)" }}>
                {card.value}
              </span>
            </div>
          ))}
        </div>
      )}

      {/* Toolbar */}
      <div className="flex items-center justify-between">
        <h3 className="text-base font-semibold tracking-tight" style={{ color: "var(--text-primary)" }}>
          Recent Sessions
        </h3>
        {entries.length > 0 && (
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={handleExportTxt}
              className="text-[11px] font-medium flex items-center gap-1.5 px-3 py-1.5 rounded-lg transition focus:outline-none focus-visible:ring-2 focus-visible:ring-blue-400/30"
              style={{ color: "var(--text-secondary)", background: "var(--bg-elevated)" }}
            >
              <Download size={12} />
              TXT
            </button>
            <button
              type="button"
              onClick={handleExportCsv}
              className="text-[11px] font-medium flex items-center gap-1.5 px-3 py-1.5 rounded-lg transition focus:outline-none focus-visible:ring-2 focus-visible:ring-blue-400/30"
              style={{ color: "var(--text-secondary)", background: "var(--bg-elevated)" }}
            >
              <Download size={12} />
              CSV
            </button>
            <button
              type="button"
              onClick={handleClearAll}
              className="text-[11px] font-medium flex items-center gap-1.5 px-3 py-1.5 rounded-lg transition focus:outline-none focus-visible:ring-2 focus-visible:ring-red-400/30"
              style={{ color: "var(--danger)", background: "var(--danger-soft)" }}
            >
              <Trash2 size={12} />
              Clear all
            </button>
          </div>
        )}
      </div>

      {/* Empty state */}
      {entries.length === 0 && !loading && (
        <div
          className="rounded-2xl p-8 text-center border border-dashed"
          style={{
            background: "var(--bg-surface)",
            borderColor: "var(--border-subtle)",
          }}
        >
          <FileText size={24} className="mx-auto mb-3" style={{ color: "var(--text-faint)" }} />
          <p className="text-sm" style={{ color: "var(--text-secondary)" }}>
            No history yet
          </p>
          <p className="text-[11px] mt-1" style={{ color: "var(--text-faint)" }}>
            Transcriptions will appear here after you record.
          </p>
        </div>
      )}

      {/* Clear all confirmation modal */}
      {showClearConfirm && (
        <div
          className="fixed inset-0 z-[9999] flex items-center justify-center p-4"
          style={{ background: "rgba(0,0,0,0.25)" }}
          onClick={() => setShowClearConfirm(false)}
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              e.stopPropagation();
              setShowClearConfirm(false);
            }
          }}
        >
          <div
            className="glass-panel rounded-2xl p-6 max-w-sm w-full"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center gap-3 mb-3">
              <div
                className="w-10 h-10 rounded-full flex items-center justify-center shrink-0"
                style={{ background: "var(--danger-soft)" }}
              >
                <AlertTriangle size={20} style={{ color: "var(--danger)" }} />
              </div>
              <h3 className="text-base font-semibold" style={{ color: "var(--text-primary)" }}>
                Delete all history?
              </h3>
            </div>
            <p className="text-sm leading-relaxed" style={{ color: "var(--text-secondary)" }}>
              This will permanently remove all transcription history. This action cannot be undone.
            </p>
            <div className="flex items-center justify-end gap-3 mt-6">
              <button
                type="button"
                autoFocus
                onClick={() => setShowClearConfirm(false)}
                className="text-sm font-medium px-4 py-2 rounded-lg transition focus:outline-none focus-visible:ring-2 focus-visible:ring-blue-400/30"
                style={{ color: "var(--text-secondary)" }}
              >
                Cancel
              </button>
              <button
                type="button"
                onClick={confirmClearAll}
                className="text-sm font-medium px-4 py-2 rounded-lg transition focus:outline-none focus-visible:ring-2 focus-visible:ring-red-400/30"
                style={{ background: "var(--danger)", color: "#fff" }}
              >
                Delete
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Entry list */}
      <div className="space-y-4">
        {entries.map((entry) => (
          <div
            key={entry.id}
            className="glass-panel rounded-[24px] p-5 transition-all duration-300 cursor-pointer group relative"
            onMouseEnter={(e) => {
              e.currentTarget.style.borderColor = "var(--border-focus)";
            }}
            onMouseLeave={(e) => {
              e.currentTarget.style.borderColor = "var(--border-subtle)";
            }}
          >
            <div className="flex flex-col md:flex-row gap-4 items-start justify-between">
              <div className="flex-1 min-w-0">
                <div className="flex items-center gap-2 mb-2">
                  <span className="text-[10px] font-medium" style={{ color: "var(--accent)" }}>
                    {formatDate(entry.timestamp_ms)}
                  </span>
                  <span className="w-1 h-1 rounded-full" style={{ background: "var(--border-subtle)" }} />
                  <span className="text-[10px]" style={{ color: "var(--text-muted)" }}>
                    {formatDuration(entry.duration_seconds)}
                  </span>
                </div>
                <p className="text-sm leading-relaxed line-clamp-2" style={{ color: "var(--text-primary)" }}>
                  {entry.text}
                </p>
              </div>
              <div className="flex items-center gap-2 shrink-0 self-end md:self-center opacity-50 group-hover:opacity-100 group-focus-within:opacity-100 transition-opacity">
                <button
                  type="button"
                  onClick={() => handleCopy(entry)}
                  className="p-2 rounded-full transition focus:outline-none focus-visible:ring-1 focus-visible:ring-blue-400/30"
                  style={{
                    color: copiedId === entry.id ? "var(--success)" : "var(--text-muted)",
                    background: copiedId === entry.id ? "var(--success-soft)" : "transparent",
                  }}
                  title="Copy"
                >
                  <Copy size={14} />
                </button>
                <button
                  type="button"
                  onClick={() => handleDelete(entry.id)}
                  className="p-2 rounded-full transition focus:outline-none focus-visible:ring-1 focus-visible:ring-red-400/30"
                  style={{ color: "var(--danger)" }}
                  title="Delete"
                >
                  <Trash2 size={14} />
                </button>
              </div>
            </div>
          </div>
        ))}
      </div>

      {/* Load more */}
      {hasMore && (
        <div className="flex justify-center">
          <button
            type="button"
            onClick={loadMore}
            disabled={loading}
            className="flex items-center gap-1.5 text-[11px] font-medium px-4 py-2 rounded-xl transition focus:outline-none focus-visible:ring-2 focus-visible:ring-blue-400/30 disabled:opacity-40 glass-panel"
            style={{ color: "var(--text-secondary)" }}
          >
            <ArrowDown size={12} />
            {loading ? "Loading…" : "Load more"}
          </button>
        </div>
      )}
    </div>
  );
}

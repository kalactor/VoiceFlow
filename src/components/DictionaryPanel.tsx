import { useEffect, useState, useCallback } from "react";
import { invoke } from "@tauri-apps/api/core";
import { BookOpen, Plus, Trash2, Pencil, Check, X, AlertCircle, ArrowRight } from "lucide-react";

interface DictionaryEntry {
  id: string;
  phrase: string;
  replacement: string;
}

export default function DictionaryPanel() {
  const [entries, setEntries] = useState<DictionaryEntry[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");

  const [newPhrase, setNewPhrase] = useState("");
  const [newReplacement, setNewReplacement] = useState("");

  const [editingId, setEditingId] = useState<string | null>(null);
  const [editPhrase, setEditPhrase] = useState("");
  const [editReplacement, setEditReplacement] = useState("");

  const fetchEntries = useCallback(async () => {
    setLoading(true);
    setError("");
    try {
      const res = await invoke<DictionaryEntry[]>("get_dictionary");
      setEntries(res);
    } catch (err) {
      setError(String(err));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    fetchEntries();
  }, [fetchEntries]);

  const handleAdd = async () => {
    if (!newPhrase.trim() || !newReplacement.trim()) return;
    setError("");
    try {
      await invoke("add_dictionary_entry", {
        phrase: newPhrase.trim(),
        replacement: newReplacement.trim(),
      });
      setNewPhrase("");
      setNewReplacement("");
      fetchEntries();
    } catch (err) {
      setError(String(err));
    }
  };

  const handleDelete = async (id: string) => {
    try {
      await invoke("remove_dictionary_entry", { id });
      fetchEntries();
    } catch {
      // ignore
    }
  };

  const startEdit = (entry: DictionaryEntry) => {
    setEditingId(entry.id);
    setEditPhrase(entry.phrase);
    setEditReplacement(entry.replacement);
  };

  const cancelEdit = () => {
    setEditingId(null);
    setEditPhrase("");
    setEditReplacement("");
  };

  const handleUpdate = async (id: string) => {
    if (!editPhrase.trim() || !editReplacement.trim()) return;
    setError("");
    try {
      await invoke("update_dictionary_entry", {
        id,
        phrase: editPhrase.trim(),
        replacement: editReplacement.trim(),
      });
      setEditingId(null);
      fetchEntries();
    } catch (err) {
      setError(String(err));
    }
  };

  return (
    <div className="space-y-6">
      {/* Header */}
      <div>
        <h2 className="text-2xl font-bold tracking-tight mb-1" style={{ color: "var(--text-primary)" }}>
          Dictionary
        </h2>
        <p className="text-sm" style={{ color: "var(--text-muted)" }}>
          Train your premium studio to recognize and auto-replace specific phrases, industry jargon, or acronyms.
        </p>
      </div>

      {error && (
        <div
          className="p-3 rounded-xl flex items-start gap-2.5"
          style={{ background: "var(--danger-soft)", border: "1px solid var(--danger-soft)" }}
        >
          <AlertCircle size={14} className="mt-0.5 shrink-0" style={{ color: "var(--danger)" }} />
          <p className="text-xs" style={{ color: "var(--danger)" }}>{error}</p>
        </div>
      )}

      {/* Add entry hero card */}
      <div className="glass-panel rounded-[24px] p-6 amber-glow relative overflow-hidden">
        <div className="relative z-10 flex flex-col md:flex-row gap-5 items-end">
          <div className="flex-1 w-full flex flex-col gap-1">
            <label className="text-[10px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-muted)" }}>
              Spoken Phrase
            </label>
            <input
              type="text"
              value={newPhrase}
              onChange={(e) => setNewPhrase(e.target.value)}
              placeholder="e.g. 'voice flow'"
              className="minimal-input text-base font-medium"
            />
          </div>
          <div className="hidden md:flex items-center justify-center pb-3" style={{ color: "var(--text-faint)" }}>
            <ArrowRight size={18} />
          </div>
          <div className="flex-1 w-full flex flex-col gap-1">
            <label className="text-[10px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-muted)" }}>
              Replacement Text
            </label>
            <input
              type="text"
              value={newReplacement}
              onChange={(e) => setNewReplacement(e.target.value)}
              placeholder="e.g. 'VoiceFlow'"
              className="minimal-input text-base font-medium"
            />
          </div>
          <button
            type="button"
            onClick={handleAdd}
            disabled={!newPhrase.trim() || !newReplacement.trim()}
            className="w-full md:w-auto shrink-0 flex items-center justify-center gap-2 px-5 py-2.5 rounded-lg text-sm font-semibold transition focus:outline-none focus-visible:ring-2 focus-visible:ring-blue-400/30 disabled:opacity-40 disabled:cursor-not-allowed"
            style={{ background: "var(--accent)", color: "#ffffff" }}
          >
            <Plus size={16} />
            Add Entry
          </button>
        </div>
      </div>

      {/* Entries list */}
      <div className="space-y-2">
        <div className="flex justify-between items-center">
          <h3 className="text-base font-semibold" style={{ color: "var(--text-primary)" }}>
            Active Replacements
          </h3>
          <span
            className="text-[10px] font-semibold px-2 py-1 rounded"
            style={{ color: "var(--text-muted)", background: "var(--bg-surface-hover)" }}
          >
            {entries.length} {entries.length === 1 ? "Entry" : "Entries"}
          </span>
        </div>

        {entries.length === 0 && !loading && (
          <div
            className="rounded-2xl p-8 text-center border border-dashed"
            style={{
              background: "var(--bg-surface)",
              borderColor: "var(--border-subtle)",
            }}
          >
            <BookOpen size={24} className="mx-auto mb-3" style={{ color: "var(--text-faint)" }} />
            <p className="text-sm" style={{ color: "var(--text-secondary)" }}>
              No dictionary entries yet
            </p>
            <p className="text-[11px] mt-1" style={{ color: "var(--text-faint)" }}>
              Add a phrase and its replacement above.
            </p>
          </div>
        )}

        {entries.map((entry) => (
          <div
            key={entry.id}
            className="glass-panel rounded-xl p-4 flex items-center justify-between group transition-all"
            onMouseEnter={(e) => {
              e.currentTarget.style.borderColor = "var(--border-focus)";
              e.currentTarget.style.background = "var(--bg-surface-hover)";
            }}
            onMouseLeave={(e) => {
              e.currentTarget.style.borderColor = "var(--border-subtle)";
              e.currentTarget.style.background = "";
            }}
          >
            {editingId === entry.id ? (
              <div className="w-full space-y-3">
                <div className="flex flex-col md:flex-row gap-4 items-end">
                  <div className="flex-1 w-full">
                    <label className="text-[10px] font-semibold uppercase tracking-wider block mb-1" style={{ color: "var(--text-muted)" }}>
                      Spoken phrase
                    </label>
                    <input
                      type="text"
                      value={editPhrase}
                      onChange={(e) => setEditPhrase(e.target.value)}
                      className="minimal-input text-sm font-medium"
                    />
                  </div>
                  <div className="hidden md:flex items-center justify-center pb-3" style={{ color: "var(--text-faint)" }}>
                    <ArrowRight size={16} />
                  </div>
                  <div className="flex-1 w-full">
                    <label className="text-[10px] font-semibold uppercase tracking-wider block mb-1" style={{ color: "var(--text-muted)" }}>
                      Replacement
                    </label>
                    <input
                      type="text"
                      value={editReplacement}
                      onChange={(e) => setEditReplacement(e.target.value)}
                      className="minimal-input text-sm font-medium"
                    />
                  </div>
                </div>
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() => handleUpdate(entry.id)}
                    className="flex items-center gap-1 px-3 py-1.5 rounded-lg text-[10px] font-medium transition focus:outline-none focus-visible:ring-1 focus-visible:ring-blue-400/30"
                    style={{ background: "var(--accent)", color: "#ffffff" }}
                  >
                    <Check size={10} />
                    Save
                  </button>
                  <button
                    type="button"
                    onClick={cancelEdit}
                    className="flex items-center gap-1 px-3 py-1.5 rounded-lg text-[10px] font-medium transition focus:outline-none focus-visible:ring-1 focus-visible:ring-blue-400/30"
                    style={{ background: "var(--bg-elevated)", color: "var(--text-secondary)" }}
                  >
                    <X size={10} />
                    Cancel
                  </button>
                </div>
              </div>
            ) : (
              <>
                <div className="flex items-center gap-4 md:gap-6 flex-1 min-w-0">
                  <div className="flex-1 min-w-0">
                    <div className="text-[10px] font-semibold uppercase tracking-wider mb-1" style={{ color: "var(--text-muted)" }}>
                      When spoken
                    </div>
                    <div className="text-sm font-medium truncate" style={{ color: "var(--text-primary)" }}>
                      "{entry.phrase}"
                    </div>
                  </div>
                  <div className="shrink-0" style={{ color: "rgba(0,122,255,0.5)" }}>
                    <ArrowRight size={16} />
                  </div>
                  <div className="flex-1 min-w-0">
                    <div className="text-[10px] font-semibold uppercase tracking-wider mb-1" style={{ color: "var(--text-muted)" }}>
                      Replace with
                    </div>
                    <div className="text-sm font-medium truncate" style={{ color: "var(--accent)" }}>
                      {entry.replacement}
                    </div>
                  </div>
                </div>
                <div className="flex items-center gap-1 shrink-0 opacity-0 group-hover:opacity-100 group-focus-within:opacity-100 transition-opacity ml-2">
                  <button
                    type="button"
                    onClick={() => startEdit(entry)}
                    className="p-2 rounded-full transition focus:outline-none focus-visible:ring-1 focus-visible:ring-blue-400/30"
                    style={{ color: "var(--text-muted)" }}
                    title="Edit"
                  >
                    <Pencil size={14} />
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
              </>
            )}
          </div>
        ))}
      </div>

      {loading && (
        <div className="text-center">
          <p className="text-[11px] animate-pulse" style={{ color: "var(--text-muted)" }}>
            Loading…
          </p>
        </div>
      )}
    </div>
  );
}

import { useState, useEffect, useCallback, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getVersion } from "@tauri-apps/api/app";
import { emit, listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-shell";
import { createPortal } from "react-dom";
import type { LucideIcon } from "lucide-react";
import {
  Mic,
  Download,
  AlertCircle,
  CheckCircle2,
  BrainCircuit,
  Loader2,
  History as HistoryIcon,
  BookOpen,
  Settings as SettingsIcon,
  Cpu,
  Keyboard,
  Palette,
  SlidersHorizontal,
  Info,
  ExternalLink,
} from "lucide-react";
import HistoryPanel from "./HistoryPanel";
import DictionaryPanel from "./DictionaryPanel";
import CustomSelect from "./CustomSelect";
import WindowChrome from "./WindowChrome";
import {
  NavItem,
  GlassCard,
  CardHeading,
  AppleSwitch,
  Stepper,
  SegmentedControl,
  SettingRow,
  RowDivider,
  Kbd,
} from "./macos";
import type { DownloadError, DownloadProgress } from "../hooks/useRecording";

interface MicrophoneInfo {
  id: string;
  name: string;
}

interface SettingsData {
  version: number;
  model_size: string;
  language: string;
  auto_paste: boolean;
  copy_only: boolean;
  paste_backend: string;
  hotkey: string;
  max_recording_seconds: number;
  microphone_id: string;
  auto_start: boolean;
  theme: string;
  recording_mode: "hold" | "toggle";
  overlay_show_rec_dot: boolean;
  overlay_show_timer: boolean;
  overlay_show_waveform: boolean;
  overlay_show_mic: boolean;
  overlay_show_app_icon: boolean;
}

const DOWNLOAD_CONFIRM_BYTES = 50 * 1024 * 1024; // 50 MB
const MIN_RECORDING_SECONDS = 5;
const MAX_RECORDING_SECONDS = 1800;

function applyTheme(theme: string) {
  const t = theme || "system";
  document.documentElement.dataset.theme = t;
  document.documentElement.style.colorScheme = t === "system" ? "light dark" : t;
  localStorage.setItem("voiceflow-theme", t);
  // Notify other windows (e.g. overlay) about the theme change.
  emit("theme-changed", { theme: t }).catch(() => {});
}

interface PendingConfirmation {
  model_size: string;
  bytes: number | null;
}

interface ModelStatus {
  model_size: string;
  label: string;
  description: string;
  english_only: boolean;
  gpu_recommended: boolean;
  filename: string;
  downloaded: boolean;
  path: string | null;
  url: string;
  expected_size: number | null;
}

interface Props {
  isRecording: boolean;
  downloadProgress: DownloadProgress | null;
  downloadDone: DownloadProgress | null;
  downloadError: DownloadError | null;
  recordingError?: string | null;
}

const LANGUAGES = [
  { code: "auto", label: "Auto-detect" },
  { code: "en", label: "English" },
  { code: "ar", label: "Arabic" },
  { code: "bg", label: "Bulgarian" },
  { code: "ca", label: "Catalan" },
  { code: "zh", label: "Chinese" },
  { code: "hr", label: "Croatian" },
  { code: "cs", label: "Czech" },
  { code: "da", label: "Danish" },
  { code: "nl", label: "Dutch" },
  { code: "fi", label: "Finnish" },
  { code: "fr", label: "French" },
  { code: "de", label: "German" },
  { code: "el", label: "Greek" },
  { code: "he", label: "Hebrew" },
  { code: "hi", label: "Hindi" },
  { code: "hu", label: "Hungarian" },
  { code: "id", label: "Indonesian" },
  { code: "it", label: "Italian" },
  { code: "ja", label: "Japanese" },
  { code: "ko", label: "Korean" },
  { code: "ms", label: "Malay" },
  { code: "nb", label: "Norwegian" },
  { code: "pl", label: "Polish" },
  { code: "pt", label: "Portuguese" },
  { code: "ro", label: "Romanian" },
  { code: "ru", label: "Russian" },
  { code: "sk", label: "Slovak" },
  { code: "sl", label: "Slovenian" },
  { code: "es", label: "Spanish" },
  { code: "sv", label: "Swedish" },
  { code: "th", label: "Thai" },
  { code: "tr", label: "Turkish" },
  { code: "uk", label: "Ukrainian" },
  { code: "ur", label: "Urdu" },
  { code: "vi", label: "Vietnamese" },
  { code: "cy", label: "Welsh" },
];

const MODIFIER_KEYS = new Set(["Control", "Shift", "Alt", "Meta"]);

function formatKeyCombo(e: React.KeyboardEvent): string | null {
  if (MODIFIER_KEYS.has(e.key)) return null;
  const parts: string[] = [];
  if (e.ctrlKey || e.metaKey) parts.push("Ctrl");
  if (e.shiftKey) parts.push("Shift");
  if (e.altKey) parts.push("Alt");
  let key = e.key;
  if (key === " ") key = "Space";
  else if (key.length === 1) key = key.toUpperCase();
  else if (key.startsWith("Arrow")) key = key.replace("Arrow", "");
  parts.push(key);
  return parts.join("+");
}

function formatBytes(bytes: number | null): string | null {
  if (!bytes) return null;
  const mb = bytes / 1024 / 1024;
  return mb >= 1024 ? `${(mb / 1024).toFixed(1)} GB` : `${Math.round(mb)} MB`;
}

const THEMES = [
  { value: "system", label: "System" },
  { value: "light", label: "Light" },
  { value: "dark", label: "Dark" },
];

// Paste keypress backend (Phase 1 Wayland). Auto picks the chain from the
// detected session; pinning one backend is useful for testing each rung.
const PASTE_BACKENDS = [
  { value: "auto", label: "Auto (recommended)" },
  { value: "wtype", label: "wtype (Hyprland / wlroots)" },
  { value: "dotool", label: "dotool (needs input group)" },
  { value: "ydotool", label: "ydotool (needs ydotoold daemon)" },
  { value: "clipboard", label: "Clipboard only (no keypress)" },
];

type SectionKey =
  | "general"
  | "models"
  | "microphone"
  | "hotkey"
  | "theme"
  | "overlay"
  | "dictionary"
  | "history"
  | "about";

const SECTION_META: Record<SectionKey, { label: string; icon: LucideIcon }> = {
  general: { label: "General", icon: SettingsIcon },
  models: { label: "Models", icon: Cpu },
  microphone: { label: "Microphone", icon: Mic },
  hotkey: { label: "Hotkey", icon: Keyboard },
  theme: { label: "Theme", icon: Palette },
  overlay: { label: "Overlay", icon: SlidersHorizontal },
  dictionary: { label: "Dictionary", icon: BookOpen },
  history: { label: "History", icon: HistoryIcon },
  about: { label: "About", icon: Info },
};

function splitHotkey(hotkey: string): string[] {
  if (!hotkey) return [];
  return hotkey
    .split("+")
    .map((p) => p.trim())
    .filter(Boolean);
}

export default function SettingsPage({
  isRecording,
  downloadProgress,
  downloadDone,
  downloadError,
  recordingError,
}: Props) {
  const [settings, setSettings] = useState<SettingsData>({
    version: 1,
    model_size: "base",
    language: "en",
    auto_paste: true,
    copy_only: false,
    paste_backend: "auto",
    hotkey: "Ctrl+Shift+F12",
    max_recording_seconds: 120,
    microphone_id: "",
    auto_start: false,
    theme: "system",
    recording_mode: "hold",
    overlay_show_rec_dot: false,
    overlay_show_timer: true,
    overlay_show_waveform: true,
    overlay_show_mic: false,
    overlay_show_app_icon: false,
  });
  const [loaded, setLoaded] = useState(false);
  const [saved, setSaved] = useState(false);
  const [saveError, setSaveError] = useState("");
  const [capturingHotkey, setCapturingHotkey] = useState(false);
  const [preloadStatus, setPreloadStatus] = useState<string | null>(null);
  const [confirmDownload, setConfirmDownload] = useState<PendingConfirmation | null>(null);
  const [activeSection, setActiveSection] = useState<SectionKey>("general");
  const [appVersion, setAppVersion] = useState("1.0.0");
  const [microphones, setMicrophones] = useState<MicrophoneInfo[]>([]);
  const [invokeError, setInvokeError] = useState<string | null>(null);
  const [modelStatus, setModelStatus] = useState<Record<string, ModelStatus>>({});
  const [modelList, setModelList] = useState<ModelStatus[]>([]);
  const [downloadRequest, setDownloadRequest] = useState<{ model_size: string; at: number } | null>(
    null,
  );
  const downloadTimeoutRef = useRef<number | null>(null);

  const handleHotkeyCapture = useCallback((e: React.KeyboardEvent) => {
    e.preventDefault();
    e.stopPropagation();
    const combo = formatKeyCombo(e);
    if (combo) {
      setSettings((s) => ({ ...s, hotkey: combo }));
      setCapturingHotkey(false);
    }
  }, []);

  const doPreload = useCallback(() => {
    setPreloadStatus("loading");
    invoke<string>("preload_model")
      .then((msg) => setPreloadStatus(msg))
      .catch((err) => setPreloadStatus(`Error: ${err}`));
  }, []);

  /* ── Initial load ── */
  useEffect(() => {
    invoke<SettingsData>("get_settings")
      .then((s) => {
        setSettings(s);
        applyTheme(s.theme);
        setLoaded(true);
      })
      .catch(console.error);

    invoke<MicrophoneInfo[]>("get_microphones").then(setMicrophones).catch(console.error);

    // Read the version from the bundle metadata so About always matches the
    // installed build instead of drifting from a hardcoded string.
    getVersion().then(setAppVersion).catch(console.error);
  }, []);

  /* ── Model status: fetch on section open + refresh on download events ── */
  const refreshModelStatus = useCallback(() => {
    invoke<ModelStatus[]>("get_model_status")
      .then((statuses) => {
        const next = Object.fromEntries(statuses.map((s) => [s.model_size, s]));
        setModelStatus(next);
        setModelList(statuses);
      })
      .catch(console.error);
  }, []);

  useEffect(() => {
    refreshModelStatus();
  }, [refreshModelStatus]);

  useEffect(() => {
    if (activeSection === "models") {
      refreshModelStatus();
    }
  }, [activeSection, refreshModelStatus]);

  // Listen for download-complete and download-error to refresh status
  // without polling.
  useEffect(() => {
    const unlisteners: (() => void)[] = [];
    const pending: Promise<() => void>[] = [];

    const track = (p: Promise<() => void>) => {
      pending.push(p);
      p.then((fn) => unlisteners.push(fn)).catch(() => {});
    };

    track(
      listen("model-download-complete", () => {
        refreshModelStatus();
      }) as Promise<() => void>,
    );
    track(
      listen("model-download-error", () => {
        refreshModelStatus();
      }) as Promise<() => void>,
    );
    track(
      listen("model-download-cancelled", () => {
        refreshModelStatus();
      }) as Promise<() => void>,
    );

    return () => {
      unlisteners.forEach((u) => u());
      pending.forEach((p) => p.then((fn) => fn()).catch(() => {}));
    };
  }, [refreshModelStatus]);

  /* ── Download lifecycle effects ── */
  useEffect(() => {
    if (downloadDone) {
      setDownloadRequest(null);
      if (downloadTimeoutRef.current) {
        window.clearTimeout(downloadTimeoutRef.current);
        downloadTimeoutRef.current = null;
      }
    }
  }, [downloadDone]);

  useEffect(() => {
    if (downloadError) {
      setDownloadRequest(null);
      setInvokeError(null);
      if (downloadTimeoutRef.current) {
        window.clearTimeout(downloadTimeoutRef.current);
        downloadTimeoutRef.current = null;
      }
    }
  }, [downloadError]);

  useEffect(() => {
    if (downloadProgress && downloadRequest) {
      setDownloadRequest(null);
      if (downloadTimeoutRef.current) {
        window.clearTimeout(downloadTimeoutRef.current);
        downloadTimeoutRef.current = null;
      }
    }
  }, [downloadProgress, downloadRequest]);

  useEffect(() => {
    if (downloadRequest && modelStatus[downloadRequest.model_size]?.downloaded) {
      setDownloadRequest(null);
      if (downloadTimeoutRef.current) {
        window.clearTimeout(downloadTimeoutRef.current);
        downloadTimeoutRef.current = null;
      }
    }
  }, [modelStatus, downloadRequest]);

  /* ── Persist settings when changed (only after initial load) ── */
  const pendingSave = useRef<ReturnType<typeof setTimeout> | null>(null);
  const latestSettings = useRef(settings);
  latestSettings.current = settings;

  const flushSettings = useCallback(() => {
    if (pendingSave.current) {
      clearTimeout(pendingSave.current);
      pendingSave.current = null;
    }
    invoke("set_settings", { settings: latestSettings.current })
      .then(() => {
        setSaved(true);
        setTimeout(() => setSaved(false), 1500);
        setSaveError("");
      })
      .catch((err) => setSaveError(String(err)));
  }, []);

  useEffect(() => {
    if (!loaded) return;
    pendingSave.current = setTimeout(() => {
      pendingSave.current = null;
      flushSettings();
    }, 350);
    return () => {
      if (pendingSave.current) clearTimeout(pendingSave.current);
    };
  }, [settings, loaded, flushSettings]);

  /* ── Flush pending save on window close / visibility change ── */
  useEffect(() => {
    const handleBeforeUnload = () => {
      if (pendingSave.current) {
        flushSettings();
      }
    };
    const handleVisibility = () => {
      if (document.hidden && pendingSave.current) {
        flushSettings();
      }
    };
    window.addEventListener("beforeunload", handleBeforeUnload);
    document.addEventListener("visibilitychange", handleVisibility);
    return () => {
      window.removeEventListener("beforeunload", handleBeforeUnload);
      document.removeEventListener("visibilitychange", handleVisibility);
    };
  }, [flushSettings]);

  const startDownload = (size: string) => {
    setInvokeError(null);
    setModelStatus((prev) => {
      const current = prev[size];
      return current ? { ...prev, [size]: { ...current, downloaded: false } } : prev;
    });
    setDownloadRequest({ model_size: size, at: Date.now() });
    if (downloadTimeoutRef.current) window.clearTimeout(downloadTimeoutRef.current);
    downloadTimeoutRef.current = window.setTimeout(() => {
      setDownloadRequest((req) => (req?.model_size === size ? null : req));
    }, 120000);
    invoke("download_model", { modelSize: size }).catch((err) => {
      const errorStr = typeof err === "string" ? err : String(err);
      setDownloadRequest(null);
      if (downloadTimeoutRef.current) {
        window.clearTimeout(downloadTimeoutRef.current);
        downloadTimeoutRef.current = null;
      }
      setInvokeError(errorStr);
    });
  };

  const triggerDownload = (size: string) => {
    const bytes = modelStatus[size]?.expected_size ?? null;
    if (bytes === null || bytes > DOWNLOAD_CONFIRM_BYTES) {
      setConfirmDownload({ model_size: size, bytes });
      return;
    }
    startDownload(size);
  };

  const activeDownload =
    downloadProgress && !modelStatus[downloadProgress.model_size]?.downloaded
      ? downloadProgress
      : null;
  const isDownloading = activeDownload !== null;
  const isRequesting = (size: string) =>
    downloadRequest?.model_size === size && !modelStatus[size]?.downloaded && !activeDownload;

  /* ── Sidebar items ── */
  const sidebarKeys: SectionKey[] = [
    "general",
    "models",
    "microphone",
    "hotkey",
    "theme",
    "overlay",
    "dictionary",
    "history",
    "about",
  ];

  const status = isRecording
    ? { label: "Recording", tone: "recording" as const }
    : isDownloading
      ? { label: "Downloading", tone: "transcribing" as const }
      : { label: "Ready", tone: "ready" as const };

  return (
    <div className="flex h-full w-full relative">
      <div className="grain-overlay" />

      {/* ── Window chrome (titlebar) ── */}
      <WindowChrome title="VoiceFlow" status={status} showTrafficLights />

      {/* ── Sidebar ── */}
      <aside className="glass-sidebar flex flex-col h-full w-sidebar-width shrink-0 z-10">
        {/* Brand */}
        <div className="px-4 pt-9 pb-4">
          <div className="flex items-center gap-2.5">
            <img
              src="icon-32.png"
              alt="VoiceFlow"
              draggable={false}
              className="w-8 h-8 rounded-lg shadow-sm"
            />
            <div>
              <h1 className="text-headline-sm font-bold text-on-surface leading-tight">
                VoiceFlow
              </h1>
            </div>
          </div>
        </div>

        {/* Nav */}
        <nav className="flex-1 px-2 flex flex-col gap-0.5">
          {sidebarKeys.map((key) => {
            const { label, icon: Icon } = SECTION_META[key];
            return (
              <NavItem
                key={key}
                active={activeSection === key}
                icon={Icon}
                label={label}
                onClick={() => setActiveSection(key)}
              />
            );
          })}
        </nav>

        {/* Footer hint */}
        <div className="px-4 pb-4 pt-2 border-t" style={{ borderTopColor: "var(--border-subtle)" }}>
          <div className="flex items-center gap-2 text-caption text-text-faint">
            <Mic size={11} />
            <span className="truncate">{settings.hotkey || "No hotkey"}</span>
          </div>
        </div>
      </aside>

      {/* ── Main content area ── */}
      <main className="flex-1 flex flex-col h-full overflow-hidden relative">
        {/* Inner toolbar */}
        <div
          className="h-11 flex items-center px-margin-window border-b justify-between shrink-0 mt-7"
          style={{ borderBottomColor: "var(--border-subtle)" }}
        >
          <h1 className="text-headline-sm text-on-surface font-semibold">
            {SECTION_META[activeSection].label}
          </h1>
        </div>

        {/* Scrollable content */}
        <div className="flex-1 overflow-y-auto custom-scrollbar relative">
          <div className="max-w-[640px] mx-auto p-margin-window space-y-stack-loose pb-8">
            {/* Save status banner (always visible when set) */}
            {saved && !saveError && (
              <div
                className="p-3 rounded-2xl flex items-center gap-2"
                style={{ background: "var(--success-soft)" }}
                role="status"
                aria-live="polite"
              >
                <CheckCircle2 size={14} style={{ color: "var(--success)" }} />
                <span className="text-xs font-medium" style={{ color: "var(--success)" }}>
                  Settings saved
                </span>
              </div>
            )}

            {saveError && (
              <div
                className="p-4 rounded-2xl flex items-start gap-3"
                style={{
                  background: "var(--danger-soft)",
                  border: "1px solid var(--danger-soft)",
                }}
                role="alert"
              >
                <AlertCircle
                  size={16}
                  className="mt-0.5 shrink-0"
                  style={{ color: "var(--danger)" }}
                />
                <div>
                  <p className="text-xs font-medium" style={{ color: "var(--danger)" }}>
                    Couldn't save settings
                  </p>
                  <p
                    className="text-[11px] mt-1 break-words"
                    style={{ color: "var(--text-muted)" }}
                  >
                    {saveError}
                  </p>
                </div>
              </div>
            )}

            {/* Error banners */}
            {downloadError && (
              <div
                className="p-4 rounded-2xl flex items-start gap-3"
                style={{
                  background: "var(--danger-soft)",
                  border: "1px solid var(--danger-soft)",
                }}
              >
                <AlertCircle
                  size={16}
                  className="mt-0.5 shrink-0"
                  style={{ color: "var(--danger)" }}
                />
                <div>
                  <p className="text-xs font-medium" style={{ color: "var(--danger)" }}>
                    Failed to download {downloadError.model_size || "selected"} model
                  </p>
                  <p
                    className="text-[11px] mt-1 break-words"
                    style={{ color: "var(--text-muted)" }}
                  >
                    {downloadError.error}
                  </p>
                </div>
              </div>
            )}

            {recordingError && (
              <div
                className="p-4 rounded-2xl flex items-start gap-3"
                style={{
                  background: "var(--danger-soft)",
                  border: "1px solid var(--danger-soft)",
                }}
              >
                <AlertCircle
                  size={16}
                  className="mt-0.5 shrink-0"
                  style={{ color: "var(--danger)" }}
                />
                <div>
                  <p className="text-xs font-medium" style={{ color: "var(--danger)" }}>
                    Recording failed
                  </p>
                  <p
                    className="text-[11px] mt-1 break-words"
                    style={{ color: "var(--text-muted)" }}
                  >
                    {recordingError}
                  </p>
                </div>
              </div>
            )}

            {invokeError && !downloadError && (
              <div
                className="p-4 rounded-2xl flex items-start gap-3"
                style={{
                  background: "var(--danger-soft)",
                  border: "1px solid var(--danger-soft)",
                }}
              >
                <AlertCircle
                  size={16}
                  className="mt-0.5 shrink-0"
                  style={{ color: "var(--danger)" }}
                />
                <div className="flex-1">
                  <p className="text-xs font-medium" style={{ color: "var(--danger)" }}>
                    Download failed
                  </p>
                  <p
                    className="text-[11px] mt-1 break-words"
                    style={{ color: "var(--text-muted)" }}
                  >
                    {invokeError}
                  </p>
                  <button
                    type="button"
                    onClick={() => setInvokeError(null)}
                    className="text-[11px] font-medium mt-2 underline"
                    style={{ color: "var(--danger)" }}
                  >
                    Dismiss
                  </button>
                </div>
              </div>
            )}

            {/* ── Section content ── */}
            {activeSection === "general" && (
              <>
                {/* Startup */}
                <GlassCard prominent>
                  <CardHeading>Startup</CardHeading>
                  <SettingRow
                    title="Launch VoiceFlow at login"
                    description="Start dictation in the background whenever you sign in."
                  >
                    <AppleSwitch
                      checked={settings.auto_start}
                      onChange={() => setSettings((s) => ({ ...s, auto_start: !s.auto_start }))}
                      ariaLabel="Launch VoiceFlow at login"
                    />
                  </SettingRow>
                </GlassCard>

                {/* Recording */}
                <GlassCard prominent>
                  <CardHeading>Recording</CardHeading>

                  <SettingRow
                    title="Maximum recording length"
                    description="Auto-stop after this duration. Range 5 s – 30 min."
                  >
                    <Stepper
                      value={settings.max_recording_seconds}
                      unit="s"
                      min={MIN_RECORDING_SECONDS}
                      max={MAX_RECORDING_SECONDS}
                      onDecrement={() =>
                        setSettings((s) => {
                          // Smart steps: 5s increments up to 60, 30s up to 300, 60s above
                          const step =
                            s.max_recording_seconds <= 60
                              ? 5
                              : s.max_recording_seconds <= 300
                                ? 30
                                : 60;
                          return {
                            ...s,
                            max_recording_seconds: Math.max(
                              MIN_RECORDING_SECONDS,
                              s.max_recording_seconds - step,
                            ),
                          };
                        })
                      }
                      onIncrement={() =>
                        setSettings((s) => {
                          const step =
                            s.max_recording_seconds < 60
                              ? 5
                              : s.max_recording_seconds < 300
                                ? 30
                                : 60;
                          return {
                            ...s,
                            max_recording_seconds: Math.min(
                              MAX_RECORDING_SECONDS,
                              s.max_recording_seconds + step,
                            ),
                          };
                        })
                      }
                      onChange={(v) => setSettings((s) => ({ ...s, max_recording_seconds: v }))}
                    />
                  </SettingRow>

                  <RowDivider />

                  <SettingRow
                    title="Recording mode"
                    description={
                      settings.recording_mode === "hold"
                        ? "Hold the shortcut to record, release to stop."
                        : "Press the shortcut to start, press again to stop."
                    }
                  >
                    <SegmentedControl
                      value={settings.recording_mode}
                      options={[
                        { value: "hold", label: "Hold" },
                        { value: "toggle", label: "Toggle" },
                      ]}
                      onChange={(v) => setSettings((s) => ({ ...s, recording_mode: v }))}
                    />
                  </SettingRow>
                </GlassCard>

                {/* Output */}
                <GlassCard prominent>
                  <CardHeading>Output</CardHeading>

                  <SettingRow
                    title="Auto-paste into active window"
                    description="Insert transcribed text where your cursor is."
                  >
                    <AppleSwitch
                      checked={settings.auto_paste}
                      onChange={() =>
                        setSettings((s) => ({
                          ...s,
                          auto_paste: !s.auto_paste,
                          // Turning on auto_paste disables copy_only
                          copy_only: !s.auto_paste ? false : s.copy_only,
                        }))
                      }
                      disabled={isRecording || settings.copy_only}
                      ariaLabel="Auto-paste into active window"
                    />
                  </SettingRow>

                  <RowDivider />

                  <SettingRow
                    title="Copy to clipboard only"
                    description="Save to clipboard without pasting. Disables auto-paste."
                  >
                    <AppleSwitch
                      checked={settings.copy_only}
                      onChange={() =>
                        setSettings((s) => ({
                          ...s,
                          copy_only: !s.copy_only,
                          // Turning on copy_only disables auto_paste
                          auto_paste: !s.copy_only ? false : s.auto_paste,
                        }))
                      }
                      disabled={isRecording}
                      ariaLabel="Copy to clipboard only"
                    />
                  </SettingRow>

                  <RowDivider />

                  <div>
                    <h3 className="text-body-md font-medium text-on-surface">Paste method</h3>
                    <p className="text-caption text-on-surface-variant mt-0.5 mb-3">
                      Which tool presses Ctrl+V after transcription. Auto picks wtype → dotool →
                      ydotool on Wayland.
                    </p>
                    <CustomSelect
                      label=""
                      value={settings.paste_backend || "auto"}
                      disabled={isRecording}
                      options={PASTE_BACKENDS}
                      onChange={(v) => setSettings((s) => ({ ...s, paste_backend: v }))}
                    />
                  </div>

                  <RowDivider />

                  <div>
                    <h3 className="text-body-md font-medium text-on-surface">Language</h3>
                    <p className="text-caption text-on-surface-variant mt-0.5 mb-3">
                      Default transcription language.
                    </p>
                    <CustomSelect
                      label=""
                      value={settings.language}
                      disabled={isRecording}
                      options={LANGUAGES.map((l) => ({ value: l.code, label: l.label }))}
                      onChange={(v) => setSettings((s) => ({ ...s, language: v }))}
                    />
                  </div>
                </GlassCard>
              </>
            )}

            {activeSection === "models" && (
              <GlassCard prominent>
                <CardHeading>Whisper Models</CardHeading>

                <div className="space-y-2.5">
                  {modelList.length === 0 && (
                    <p className="text-caption text-text-faint py-2">Loading models…</p>
                  )}
                  {modelList.map((model) => {
                    const status = modelStatus[model.model_size] ?? model;
                    const rowDownload =
                      activeDownload?.model_size === model.model_size ? activeDownload : null;
                    const downloadingThis = rowDownload !== null;
                    const downloaded = status.downloaded === true;
                    const isActive = settings.model_size === model.model_size;
                    const sizeLabel = formatBytes(model.expected_size);

                    return (
                      <div
                        key={model.model_size}
                        className="glass-regular rounded-xl p-3 space-y-2"
                        style={isActive ? { background: "var(--accent-soft)" } : undefined}
                      >
                        <div className="flex items-center justify-between gap-3">
                          <div className="flex items-center gap-2.5 min-w-0 flex-1">
                            {downloaded ? (
                              <CheckCircle2
                                size={14}
                                style={{ color: "var(--success)" }}
                                strokeWidth={2.5}
                              />
                            ) : downloadingThis ? (
                              <Loader2
                                size={14}
                                className="animate-spin shrink-0"
                                style={{ color: "var(--accent)" }}
                              />
                            ) : (
                              <Download
                                size={14}
                                className="shrink-0"
                                style={{ color: "var(--text-faint)" }}
                              />
                            )}
                            <div className="min-w-0">
                              <h3 className="text-body-md font-medium text-on-surface">
                                {model.label}
                                {model.gpu_recommended && (
                                  <span
                                    className="ml-2 text-[10px] font-semibold uppercase tracking-wide align-middle px-1.5 py-0.5 rounded"
                                    style={{
                                      color: "var(--text-secondary)",
                                      background: "var(--bg-surface-hover)",
                                    }}
                                  >
                                    GPU
                                  </span>
                                )}
                                {isActive && (
                                  <span
                                    className="ml-2 text-label-bold"
                                    style={{ color: "var(--accent)" }}
                                  >
                                    · Active
                                  </span>
                                )}
                              </h3>
                              <p
                                className="text-caption leading-snug"
                                style={{ color: "var(--text-faint)" }}
                              >
                                {model.description}
                                {sizeLabel ? ` · ${sizeLabel}` : ""}
                              </p>
                            </div>
                          </div>

                          <div className="flex items-center gap-2 shrink-0">
                            {downloaded ? (
                              !isActive && (
                                <button
                                  type="button"
                                  onClick={() =>
                                    setSettings((s) => ({ ...s, model_size: model.model_size }))
                                  }
                                  className="text-[12px] font-semibold px-3 py-1.5 rounded-lg transition no-drag hover:brightness-110"
                                  style={{
                                    color: "#ffffff",
                                    background: "var(--accent)",
                                  }}
                                >
                                  Use
                                </button>
                              )
                            ) : downloadingThis ? (
                              <span
                                className="text-[11px] font-medium tabular-nums"
                                style={{ color: "var(--accent)" }}
                              >
                                {rowDownload.progress}%
                              </span>
                            ) : (
                              <button
                                type="button"
                                onClick={() => triggerDownload(model.model_size)}
                                disabled={isDownloading || isRequesting(model.model_size)}
                                className="text-[12px] font-semibold px-3 py-1.5 rounded-lg flex items-center gap-1.5 transition no-drag disabled:opacity-40"
                                style={{
                                  color:
                                    isDownloading || isRequesting(model.model_size)
                                      ? "var(--text-secondary)"
                                      : "#ffffff",
                                  background:
                                    isDownloading || isRequesting(model.model_size)
                                      ? "var(--bg-elevated)"
                                      : "var(--accent)",
                                }}
                              >
                                {isRequesting(model.model_size) ? (
                                  <>
                                    <Loader2 size={12} className="animate-spin" />
                                    Requesting…
                                  </>
                                ) : (
                                  <>
                                    <Download size={12} />
                                    {isDownloading ? "Busy" : "Get"}
                                  </>
                                )}
                              </button>
                            )}
                          </div>
                        </div>

                        {downloadingThis && (
                          <div>
                            <div
                              className="h-1.5 rounded-full overflow-hidden"
                              style={{ background: "var(--bg-surface-hover)" }}
                            >
                              <div
                                className="h-full rounded-full transition-all duration-500"
                                style={{
                                  width: rowDownload.total > 0 ? `${rowDownload.progress}%` : "40%",
                                  background: "var(--accent)",
                                  boxShadow: "0 0 8px var(--accent-glow)",
                                  opacity: rowDownload.total === 0 ? 0.6 : 1,
                                }}
                              />
                            </div>
                            <div className="flex items-center justify-between mt-1.5">
                              <p className="text-[10px] text-text-faint">
                                {rowDownload.total > 0
                                  ? `${(rowDownload.downloaded / 1024 / 1024).toFixed(1)} / ${(rowDownload.total / 1024 / 1024).toFixed(1)} MB`
                                  : `${(rowDownload.downloaded / 1024 / 1024).toFixed(1)} MB`}
                              </p>
                              <button
                                type="button"
                                onClick={() => {
                                  invoke("cancel_download").catch(console.error);
                                  setDownloadRequest(null);
                                  if (downloadTimeoutRef.current) {
                                    window.clearTimeout(downloadTimeoutRef.current);
                                    downloadTimeoutRef.current = null;
                                  }
                                }}
                                className="text-[10px] font-medium transition no-drag"
                                style={{ color: "var(--danger)" }}
                              >
                                Cancel
                              </button>
                            </div>
                          </div>
                        )}
                      </div>
                    );
                  })}
                </div>
              </GlassCard>
            )}

            {activeSection === "microphone" && (
              <GlassCard prominent>
                <CardHeading>Microphone</CardHeading>
                <SettingRow
                  title="Input device"
                  description="Select which microphone VoiceFlow records from."
                >
                  <CustomSelect
                    label=""
                    value={settings.microphone_id}
                    disabled={isRecording || microphones.length === 0}
                    options={[
                      { value: "", label: "Default microphone" },
                      ...microphones.map((m) => ({ value: m.id, label: m.name })),
                    ]}
                    onChange={(v) => setSettings((s) => ({ ...s, microphone_id: v }))}
                  />
                </SettingRow>
                {microphones.length === 0 && (
                  <p className="text-caption text-text-faint">
                    No microphones detected. Connect an input device and reload.
                  </p>
                )}
              </GlassCard>
            )}

            {activeSection === "hotkey" && (
              <GlassCard prominent>
                <CardHeading>Global Shortcut</CardHeading>
                {capturingHotkey ? (
                  <input
                    autoFocus
                    readOnly
                    value="Press a key combination…"
                    aria-label="Capturing new shortcut"
                    disabled={isRecording}
                    onKeyDown={handleHotkeyCapture}
                    onBlur={() => setCapturingHotkey(false)}
                    className="w-full rounded-xl px-4 py-4 text-center text-sm animate-pulse cursor-default focus:outline-none font-mono no-drag"
                    style={{
                      background: "var(--accent-soft)",
                      color: "var(--accent)",
                      border: "1px solid var(--accent-medium)",
                    }}
                  />
                ) : (
                  <button
                    type="button"
                    disabled={isRecording}
                    onClick={() => setCapturingHotkey(true)}
                    className="w-full glass-regular rounded-xl px-4 py-5 text-center transition-all duration-300 ease-apple-spring group hover:brightness-95 focus:outline-none focus-visible:ring-2 focus-visible:ring-primary/30 no-drag"
                    style={{ border: "1px dashed var(--border-subtle)" }}
                  >
                    <Keyboard
                      size={28}
                      className="mx-auto mb-2 opacity-70 group-hover:opacity-100 transition"
                      style={{ color: "var(--accent)" }}
                    />
                    <p className="text-body-md mb-3" style={{ color: "var(--text-secondary)" }}>
                      {isRecording ? "Cannot change while recording" : "Click to record new hotkey"}
                    </p>
                    <div className="flex gap-2 items-center justify-center flex-wrap">
                      {splitHotkey(settings.hotkey).map((key, i) => (
                        <Kbd key={i}>{key}</Kbd>
                      ))}
                      {splitHotkey(settings.hotkey).length === 0 && (
                        <span className="text-caption text-text-faint">No hotkey set</span>
                      )}
                    </div>
                  </button>
                )}
                <p className="text-caption text-text-faint">
                  Tip: use a modifier (Ctrl, Alt, Shift) plus a function key for global reliability.
                </p>
              </GlassCard>
            )}

            {activeSection === "theme" && (
              <GlassCard prominent>
                <CardHeading>Appearance</CardHeading>
                <SettingRow title="Theme" description="Match your system or pick a fixed look.">
                  <SegmentedControl
                    value={settings.theme}
                    options={THEMES}
                    onChange={(v) => {
                      setSettings((s) => ({ ...s, theme: v }));
                      applyTheme(v);
                    }}
                  />
                </SettingRow>
              </GlassCard>
            )}

            {activeSection === "overlay" && (
              <GlassCard prominent>
                <CardHeading>Recording Pill</CardHeading>
                <p className="text-caption -mt-2 mb-1" style={{ color: "var(--text-faint)" }}>
                  Choose what the on-screen pill shows while recording. Takes effect on your next
                  recording.
                </p>

                <SettingRow
                  title="Recording indicator"
                  description="Pulsing red dot while capturing audio."
                >
                  <AppleSwitch
                    checked={settings.overlay_show_rec_dot}
                    onChange={() =>
                      setSettings((s) => ({ ...s, overlay_show_rec_dot: !s.overlay_show_rec_dot }))
                    }
                    ariaLabel="Recording indicator"
                  />
                </SettingRow>

                <RowDivider />

                <SettingRow title="Timer" description="Elapsed recording time (MM:SS).">
                  <AppleSwitch
                    checked={settings.overlay_show_timer}
                    onChange={() =>
                      setSettings((s) => ({ ...s, overlay_show_timer: !s.overlay_show_timer }))
                    }
                    ariaLabel="Recording timer"
                  />
                </SettingRow>

                <RowDivider />

                <SettingRow title="Waveform" description="Live bars showing incoming audio level.">
                  <AppleSwitch
                    checked={settings.overlay_show_waveform}
                    onChange={() =>
                      setSettings((s) => ({
                        ...s,
                        overlay_show_waveform: !s.overlay_show_waveform,
                      }))
                    }
                    ariaLabel="Audio waveform"
                  />
                </SettingRow>

                <RowDivider />

                <SettingRow
                  title="Microphone icon"
                  description="Small mic glyph at the end of the pill."
                >
                  <AppleSwitch
                    checked={settings.overlay_show_mic}
                    onChange={() =>
                      setSettings((s) => ({ ...s, overlay_show_mic: !s.overlay_show_mic }))
                    }
                    ariaLabel="Microphone icon"
                  />
                </SettingRow>

                <RowDivider />

                <SettingRow title="App icon" description="VoiceFlow icon at the front of the pill.">
                  <AppleSwitch
                    checked={settings.overlay_show_app_icon}
                    onChange={() =>
                      setSettings((s) => ({
                        ...s,
                        overlay_show_app_icon: !s.overlay_show_app_icon,
                      }))
                    }
                    ariaLabel="App icon"
                  />
                </SettingRow>

                <p className="text-caption mt-3" style={{ color: "var(--text-faint)" }}>
                  Tip: turn everything on except the icon for the full pill, or keep just the
                  waveform for a minimal look. The indicator is always kept if everything else is
                  off.
                </p>
              </GlassCard>
            )}

            {activeSection === "dictionary" && <DictionaryPanel />}

            {activeSection === "history" && <HistoryPanel />}

            {activeSection === "about" && (
              <>
                <GlassCard prominent>
                  <div className="flex items-center gap-4">
                    <img
                      src="icon-128.png"
                      alt="VoiceFlow"
                      draggable={false}
                      className="w-16 h-16 squircle shadow-lg"
                    />
                    <div>
                      <h2 className="text-headline-sm font-bold text-on-surface">VoiceFlow</h2>
                      <p className="text-caption text-text-faint">
                        v{appVersion} · Local voice dictation
                      </p>
                    </div>
                  </div>
                  <p
                    className="text-body-md leading-relaxed"
                    style={{ color: "var(--text-secondary)" }}
                  >
                    VoiceFlow transcribes your voice locally using Whisper. No audio leaves your
                    machine.
                  </p>
                  <div
                    className="flex flex-col gap-2 pt-3"
                    style={{ borderTop: "1px solid var(--border-subtle)" }}
                  >
                    <div className="flex items-center justify-between gap-4">
                      <span className="text-caption text-text-faint">Developer</span>
                      <span className="text-caption font-medium text-on-surface">Amit Kumar</span>
                    </div>
                    <div className="flex items-center justify-between gap-4">
                      <span className="text-caption text-text-faint">Portfolio</span>
                      <button
                        type="button"
                        onClick={() => {
                          open("https://amityadav.in").catch(console.error);
                        }}
                        className="text-caption font-medium inline-flex items-center gap-1 no-drag transition hover:brightness-110"
                        style={{ color: "var(--accent)" }}
                        title="Open amityadav.in in your browser"
                      >
                        amityadav.in
                        <ExternalLink size={12} aria-hidden />
                      </button>
                    </div>
                  </div>
                </GlassCard>

                <GlassCard prominent>
                  <CardHeading>Model</CardHeading>
                  <button
                    type="button"
                    onClick={doPreload}
                    disabled={preloadStatus === "loading" || isRecording}
                    className="w-full glass-regular rounded-xl px-4 py-3 text-sm font-semibold transition flex items-center justify-center gap-2 no-drag disabled:opacity-40 hover:brightness-95"
                    style={{ color: "var(--text-primary)" }}
                  >
                    {preloadStatus === "loading" ? (
                      <Loader2 size={14} className="animate-spin" />
                    ) : (
                      <BrainCircuit size={14} />
                    )}
                    {preloadStatus === "loading" ? "Loading model…" : "Preload Model"}
                  </button>
                  <button
                    type="button"
                    disabled={isRecording}
                    onClick={() => {
                      invoke<string>("unload_model")
                        .then((msg) => setPreloadStatus(msg))
                        .catch((err) => setPreloadStatus(`Error: ${err}`));
                    }}
                    className="w-full px-4 py-3 text-sm font-semibold rounded-xl transition flex items-center justify-center gap-2 no-drag disabled:opacity-40 hover:brightness-95"
                    style={{
                      background: "var(--danger-soft)",
                      color: "var(--danger)",
                      border: "1px solid var(--danger-soft)",
                    }}
                  >
                    Unload Model
                  </button>
                  {preloadStatus && preloadStatus !== "loading" && (
                    <p
                      className="text-xs text-center mt-1"
                      style={{
                        color: preloadStatus.startsWith("Error")
                          ? "var(--danger)"
                          : "var(--success)",
                      }}
                    >
                      {preloadStatus}
                    </p>
                  )}
                </GlassCard>
              </>
            )}
          </div>
        </div>
      </main>

      {/* Confirm download modal (portaled to body so it doesn't scroll with content) */}
      {confirmDownload &&
        createPortal(
          <div
            role="dialog"
            aria-modal="true"
            aria-labelledby="confirm-download-title"
            className="fixed inset-0 z-[100] flex items-center justify-center p-4"
            style={{ background: "rgba(0,0,0,0.4)", backdropFilter: "blur(8px)" }}
            onClick={() => setConfirmDownload(null)}
          >
            <div
              className="rounded-2xl p-6 w-full max-w-sm"
              style={{
                background: "var(--bg-surface)",
                border: "1px solid var(--border-subtle)",
                boxShadow: "0 24px 64px rgba(0, 0, 0, 0.24)",
              }}
              onClick={(e) => e.stopPropagation()}
            >
              <h3
                id="confirm-download-title"
                className="text-sm font-semibold mb-2 text-on-surface"
              >
                Download{" "}
                {modelStatus[confirmDownload.model_size]?.label ?? confirmDownload.model_size}{" "}
                model?
              </h3>
              <p className="text-xs leading-relaxed text-on-surface-variant">
                This will download approximately{" "}
                <span className="font-medium" style={{ color: "var(--accent)" }}>
                  {confirmDownload.bytes
                    ? `${(confirmDownload.bytes / 1024 / 1024).toFixed(1)} MB`
                    : "a large file"}
                </span>{" "}
                from Hugging Face. Continue?
              </p>
              <div className="mt-4 flex justify-end gap-2">
                <button
                  type="button"
                  autoFocus
                  onClick={() => setConfirmDownload(null)}
                  className="px-3.5 py-2 rounded-lg text-xs font-medium transition no-drag hover:brightness-95"
                  style={{
                    color: "var(--text-primary)",
                    background: "var(--bg-surface-hover)",
                  }}
                >
                  Cancel
                </button>
                <button
                  type="button"
                  onClick={() => {
                    const size = confirmDownload.model_size;
                    setConfirmDownload(null);
                    startDownload(size);
                  }}
                  className="px-3.5 py-2 rounded-lg text-xs font-semibold transition no-drag hover:brightness-110"
                  style={{ background: "var(--accent)", color: "#ffffff" }}
                >
                  Download anyway
                </button>
              </div>
            </div>
          </div>,
          document.body,
        )}
    </div>
  );
}

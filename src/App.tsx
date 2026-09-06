import { useEffect, useState, useCallback } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import Overlay from "./components/Overlay";
import SettingsPage from "./components/SettingsPage";
import FirstLaunchSplash from "./components/FirstLaunchSplash";
import TranscriptToast from "./components/TranscriptToast";
import { useRecording } from "./hooks/useRecording";

function applyTheme(theme: string) {
  const t = theme || "system";
  document.documentElement.dataset.theme = t;
  document.documentElement.style.colorScheme = t === "system" ? "light dark" : t;
  localStorage.setItem("voiceflow-theme", t);
}

function App() {
  // Detect overlay mode synchronously via URL so we never render null
  // (which would show a blank/black window while async setup runs).
  const params = new URLSearchParams(window.location.search);
  const isOverlay = params.get("mode") === "overlay";

  const [windowLabel, setWindowLabel] = useState("");
  const [showSplash, setShowSplash] = useState(false);
  const { transcript, downloadProgress, downloadDone, downloadError, isRecording, recordingError, clearTranscript } =
    useRecording();

  useEffect(() => {
    const setup = async () => {
      const win = getCurrentWindow();
      const label = win.label;
      setWindowLabel(label);

      if (isOverlay) {
        await win.setAlwaysOnTop(true);
        await win.setSkipTaskbar(true);
      }

      // Apply persisted theme
      try {
        const settings = await invoke<{ theme: string }>("get_settings");
        applyTheme(settings.theme);
      } catch {
        applyTheme("system");
      }

      // Check if this is first launch (no models downloaded).
      if (label === "main") {
        try {
          const statuses = await invoke<Array<{ downloaded: boolean }>>("get_model_status");
          const anyDownloaded = statuses.some((s) => s.downloaded);
          if (!anyDownloaded) {
            setShowSplash(true);
          }
        } catch {
          // proceed normally
        }
      }
    };
    setup();
  }, [isOverlay]);

  const handleSplashDismiss = useCallback(() => {
    setShowSplash(false);
  }, []);

  if (isOverlay) {
    return <Overlay />;
  }

  if (!windowLabel) {
    return null;
  }

  return (
    <div className="w-full h-screen overflow-hidden relative bg-mesh-animated">
      <div className="bg-mesh-layer bg-mesh-light dark:bg-mesh-dark" />
      <SettingsPage
        isRecording={isRecording}
        downloadProgress={downloadProgress}
        downloadDone={downloadDone}
        downloadError={downloadError}
        recordingError={recordingError}
      />

      {/* First-launch splash overlay */}
      {showSplash && <FirstLaunchSplash onDismiss={handleSplashDismiss} />}

      {/* Transcript toast */}
      <TranscriptToast text={transcript} onDismiss={clearTranscript} />
    </div>
  );
}

export default App;

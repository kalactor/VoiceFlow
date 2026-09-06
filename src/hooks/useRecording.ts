import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";

export interface DownloadProgress {
  model_size: string;
  progress: number;
  downloaded: number;
  total: number;
  url?: string;
}

export interface DownloadError {
  model_size: string;
  error: string;
}

export interface RecordingState {
  isRecording: boolean;
  isTranscribing: boolean;
  amplitude: number;
  transcript: string;
  downloadProgress: DownloadProgress | null;
  downloadDone: DownloadProgress | null;
  downloadError: DownloadError | null;
  recordingError: string | null;
  clearTranscript: () => void;
}

export function useRecording(): RecordingState {
  const [isRecording, setIsRecording] = useState(false);
  const [isTranscribing, setIsTranscribing] = useState(false);
  const [amplitude, setAmplitude] = useState(0);
  const [transcript, setTranscript] = useState("");
  const [downloadProgress, setDownloadProgress] =
    useState<DownloadProgress | null>(null);
  const [downloadDone, setDownloadDone] = useState<DownloadProgress | null>(null);
  const [downloadError, setDownloadError] = useState<DownloadError | null>(null);
  const [recordingError, setRecordingError] = useState<string | null>(null);
  const hideTimer = useRef<number | null>(null);
  const transcribingTimer = useRef<number | null>(null);
  const downloadTimeout = useRef<number | null>(null);

  useEffect(() => {
    const unlistenFns: (() => void)[] = [];
    const pending = new Set<Promise<() => void>>();

    const track = (p: Promise<() => void>) => {
      pending.add(p);
      p.then((fn) => {
        pending.delete(p);
        unlistenFns.push(fn);
      }).catch(() => {
        pending.delete(p);
      });
    };

    track(
      listen("recording-started", (_event: { payload: { recording_mode: string } }) => {
        setIsRecording(true);
        setIsTranscribing(false);
        setTranscript("");
        setRecordingError(null);
        if (transcribingTimer.current) window.clearTimeout(transcribingTimer.current);
      })
    );

    track(
      listen("recording-finished", () => {
        setIsRecording(false);
        setIsTranscribing(true);
        setAmplitude(0);
      })
    );

    track(
      listen("amplitude", (event: { payload: number }) => {
        setAmplitude(event.payload);
      })
    );

    track(
      listen("transcription-done", (event: { payload: { text: string; duration_seconds: number; word_count: number } }) => {
        setIsRecording(false);
        setAmplitude(0);
        setTranscript(event.payload.text);
        if (hideTimer.current) window.clearTimeout(hideTimer.current);
        hideTimer.current = window.setTimeout(() => setTranscript(""), 4000);
        // Keep transcribing state visible while overlay shows stats
        if (transcribingTimer.current) window.clearTimeout(transcribingTimer.current);
        transcribingTimer.current = window.setTimeout(() => {
          setIsTranscribing(false);
        }, 2200);
      })
    );

    track(
      listen("recording-error", (event: { payload: string }) => {
        setRecordingError(event.payload);
        setIsRecording(false);
        setIsTranscribing(false);
        setAmplitude(0);
      })
    );

    const resetDownloadTimeout = () => {
      if (downloadTimeout.current) window.clearTimeout(downloadTimeout.current);
      downloadTimeout.current = window.setTimeout(() => {
        setDownloadProgress(null);
      }, 10 * 60 * 1000); // 10 minutes
    };
    const clearDownloadTimeout = () => {
      if (downloadTimeout.current) {
        window.clearTimeout(downloadTimeout.current);
        downloadTimeout.current = null;
      }
    };

    track(
      listen("model-download-started", (event: { payload: DownloadProgress }) => {
        setDownloadDone(null);
        setDownloadError(null);
        setDownloadProgress(event.payload);
        resetDownloadTimeout();
      })
    );

    track(
      listen("model-download-progress", (event: { payload: DownloadProgress }) => {
        setDownloadProgress(event.payload);
        resetDownloadTimeout();
      })
    );

    track(
      listen("model-download-complete", (event: { payload: DownloadProgress }) => {
        setDownloadProgress(null);
        setDownloadDone(event.payload);
        setDownloadError(null);
        clearDownloadTimeout();
      })
    );

    track(
      listen("model-download-error", (event: { payload: DownloadError }) => {
        setDownloadProgress(null);
        setDownloadDone(null);
        setDownloadError(event.payload);
        clearDownloadTimeout();
      })
    );

    // User-initiated cancellation — clear state without showing an error.
    track(
      listen("model-download-cancelled", () => {
        setDownloadProgress(null);
        setDownloadDone(null);
        setDownloadError(null);
        clearDownloadTimeout();
      })
    );

    return () => {
      // Unlisten any already-resolved listeners.
      unlistenFns.forEach((u) => u());
      // For pending promises, capture the unlisten fn when it resolves.
      pending.forEach((p) => {
        p.then((fn) => fn()).catch(() => {});
      });
      if (hideTimer.current) window.clearTimeout(hideTimer.current);
      if (transcribingTimer.current) window.clearTimeout(transcribingTimer.current);
      clearDownloadTimeout();
    };
  }, []);

  const clearTranscript = () => {
    setTranscript("");
    if (hideTimer.current) {
      window.clearTimeout(hideTimer.current);
      hideTimer.current = null;
    }
  };

  return {
    isRecording,
    isTranscribing,
    amplitude,
    transcript,
    downloadProgress,
    downloadDone,
    downloadError,
    recordingError,
    clearTranscript,
  };
}

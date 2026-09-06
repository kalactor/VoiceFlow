import type { ReactNode } from "react";
import { Settings as SettingsIcon, HelpCircle, Minus, Square, X } from "lucide-react";
import { getCurrentWindow } from "@tauri-apps/api/window";

interface WindowChromeProps {
  title: string;
  status?: { label: string; tone: "ready" | "recording" | "transcribing" | "error" };
  onHelpClick?: () => void;
  onSettingsClick?: () => void;
  showTrafficLights?: boolean;
  rightSlot?: ReactNode;
}

const TONE_STYLES: Record<NonNullable<WindowChromeProps["status"]>["tone"], string> = {
  ready: "bg-[#34c759] shadow-[0_0_8px_rgba(52,199,89,0.5)]",
  recording: "bg-[#ff453a] shadow-[0_0_8px_rgba(255,69,58,0.5)]",
  transcribing: "bg-[#0a84ff] shadow-[0_0_8px_rgba(10,132,255,0.5)]",
  error: "bg-[#ff3b30] shadow-[0_0_8px_rgba(255,59,58,0.5)]",
};

const IS_MACOS = navigator.userAgent.includes("Macintosh") || navigator.userAgent.includes("Mac OS");

function MacTrafficLights({
  onClose,
  onMinimize,
  onMaximize,
}: {
  onClose: () => void;
  onMinimize: () => void;
  onMaximize: () => void;
}) {
  return (
    <div className="flex gap-1.5 no-drag">
      <button
        type="button"
        onClick={onClose}
        aria-label="Close"
        className="w-3 h-3 rounded-full bg-[#ff5f56] hover:brightness-110 transition focus:outline-none focus:ring-2 focus:ring-black/20"
      />
      <button
        type="button"
        onClick={onMinimize}
        aria-label="Minimize"
        className="w-3 h-3 rounded-full bg-[#ffbd2e] hover:brightness-110 transition focus:outline-none focus:ring-2 focus:ring-black/20"
      />
      <button
        type="button"
        onClick={onMaximize}
        aria-label="Maximize"
        className="w-3 h-3 rounded-full bg-[#27c93f] hover:brightness-110 transition focus:outline-none focus:ring-2 focus:ring-black/20"
      />
    </div>
  );
}

function WindowsControls({
  onClose,
  onMinimize,
  onMaximize,
}: {
  onClose: () => void;
  onMinimize: () => void;
  onMaximize: () => void;
}) {
  return (
    <div className="flex no-drag h-full">
      <button
        type="button"
        onClick={onMinimize}
        aria-label="Minimize"
        className="w-11 h-full flex items-center justify-center transition-colors hover:bg-black/8 dark:hover:bg-white/8 focus:outline-none"
        style={{ color: "var(--text-secondary)" }}
      >
        <Minus size={14} strokeWidth={1.5} />
      </button>
      <button
        type="button"
        onClick={onMaximize}
        aria-label="Maximize"
        className="w-11 h-full flex items-center justify-center transition-colors hover:bg-black/8 dark:hover:bg-white/8 focus:outline-none"
        style={{ color: "var(--text-secondary)" }}
      >
        <Square size={11} strokeWidth={1.5} />
      </button>
      <button
        type="button"
        onClick={onClose}
        aria-label="Close"
        className="w-11 h-full flex items-center justify-center transition-colors hover:bg-[#e81123] hover:text-white focus:outline-none"
        style={{ color: "var(--text-secondary)" }}
      >
        <X size={14} strokeWidth={1.5} />
      </button>
    </div>
  );
}

export default function WindowChrome({
  title,
  status,
  onHelpClick,
  onSettingsClick,
  showTrafficLights = true,
  rightSlot,
}: WindowChromeProps) {
  const win = getCurrentWindow();

  const handleMinimize = () => {
    win.minimize().catch(console.error);
  };
  const handleMaximize = async () => {
    try {
      const isMax = await win.isMaximized();
      if (isMax) await win.unmaximize();
      else await win.maximize();
    } catch (e) {
      console.error(e);
    }
  };
  const handleClose = () => {
    win.close().catch(console.error);
  };

  return (
    <header
      data-tauri-drag-region
      onDoubleClick={handleMaximize}
      className="flex justify-between items-center w-full h-titlebar-h bg-transparent absolute top-0 left-0 right-0 z-20 cursor-default select-none"
      style={{ paddingLeft: IS_MACOS ? "var(--margin-window)" : "var(--margin-window)", paddingRight: IS_MACOS ? "var(--margin-window)" : "0" }}
    >
      <div className="flex items-center gap-2">
        {showTrafficLights && IS_MACOS && (
          <MacTrafficLights
            onClose={handleClose}
            onMinimize={handleMinimize}
            onMaximize={handleMaximize}
          />
        )}
      </div>

      {title && (
        <div
          data-tauri-drag-region
          className="absolute left-1/2 -translate-x-1/2 text-headline-sm text-on-surface-variant font-medium pointer-events-none"
        >
          {title}
        </div>
      )}

      <div className="flex items-center gap-3 h-full">
        {rightSlot}
        {status && (
          <div className="flex items-center gap-2">
            <span className="text-caption text-on-surface-variant">
              {status.label}
            </span>
            <span className={`w-2 h-2 rounded-full ${TONE_STYLES[status.tone]}`} />
          </div>
        )}
        {onSettingsClick && (
          <button
            type="button"
            onClick={onSettingsClick}
            className="text-on-surface-variant hover:bg-black/5 dark:hover:bg-white/10 rounded p-1 transition-colors no-drag"
            aria-label="Settings"
          >
            <SettingsIcon size={16} strokeWidth={1.75} />
          </button>
        )}
        {onHelpClick && (
          <button
            type="button"
            onClick={onHelpClick}
            className="text-on-surface-variant hover:bg-black/5 dark:hover:bg-white/10 rounded p-1 transition-colors no-drag"
            aria-label="Help"
          >
            <HelpCircle size={16} strokeWidth={1.75} />
          </button>
        )}
        {/* Windows/Linux: window controls on the right */}
        {showTrafficLights && !IS_MACOS && (
          <WindowsControls
            onClose={handleClose}
            onMinimize={handleMinimize}
            onMaximize={handleMaximize}
          />
        )}
      </div>
    </header>
  );
}

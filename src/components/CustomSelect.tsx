import { useState, useRef, useEffect, useLayoutEffect } from "react";
import { createPortal } from "react-dom";
import { ChevronDown } from "lucide-react";

interface Option {
  value: string;
  label: string;
}

interface CustomSelectProps {
  label?: string;
  value: string;
  options: Option[];
  onChange: (value: string) => void;
  disabled?: boolean;
  placeholder?: string;
}

export default function CustomSelect({
  label,
  value,
  options,
  onChange,
  disabled,
  placeholder = "Select…",
}: CustomSelectProps) {
  const [open, setOpen] = useState(false);
  const containerRef = useRef<HTMLDivElement>(null);
  const dropdownRef = useRef<HTMLDivElement>(null);
  const buttonRef = useRef<HTMLButtonElement>(null);
  const [dropdownPos, setDropdownPos] = useState({ top: 0, left: 0, width: 0, maxHeight: 280 });
  const measureCanvas = useRef<HTMLCanvasElement | null>(null);
  const selectedLabel = options.find((o) => o.value === value)?.label ?? placeholder;
  // Stable key of the option labels; drives a width re-measure when the list
  // content changes (e.g. the async mic list resolves while open).
  const labelsKey = options.map((o) => o.label).join("\u0000");

  useEffect(() => {
    const handleClick = (e: MouseEvent) => {
      const target = e.target as Node;
      const insideContainer = containerRef.current?.contains(target) ?? false;
      const insideDropdown = dropdownRef.current?.contains(target) ?? false;
      if (!insideContainer && !insideDropdown) {
        setOpen(false);
      }
    };
    if (open) {
      document.addEventListener("mousedown", handleClick);
    }
    return () => document.removeEventListener("mousedown", handleClick);
  }, [open]);

  useLayoutEffect(() => {
    const updatePos = () => {
      if (buttonRef.current) {
        const rect = buttonRef.current.getBoundingClientRect();
        // Long lists (e.g. microphones) must not run off the small (640px)
        // settings window. Open on whichever side has more room, cap the
        // height with a scroll, and never clamp so small that options get
        // cut off — a dropdown that only shows one row reads as "broken".
        const ROW_H = 42;
        const MAX_H = 320;
        const GAP = 6;
        const MARGIN = 8;
        const spaceBelow = window.innerHeight - rect.bottom - MARGIN;
        const spaceAbove = rect.top - MARGIN;
        // Prefer down unless up genuinely has more usable room.
        const openUp = spaceAbove > spaceBelow && spaceBelow < MAX_H;
        const available = Math.max(openUp ? spaceAbove : spaceBelow, ROW_H + 12);
        const contentH = options.length * ROW_H + 12;
        const maxHeight = Math.min(MAX_H, available, Math.max(contentH, ROW_H + 12));

        // Adaptive width: grow to fit the widest option label so names never
        // truncate. Measure the label text with a cached canvas using the
        // button's font (semibold — the selected row is bold — to avoid
        // under-sizing). Never narrower than the trigger, never wider than
        // the space to the window edge.
        const measureContentWidth = (): number => {
          const canvas =
            measureCanvas.current ?? (measureCanvas.current = document.createElement("canvas"));
          const ctx = canvas.getContext("2d");
          if (!ctx) return 0;
          const cs = window.getComputedStyle(buttonRef.current!);
          ctx.font = `600 14px ${cs.fontFamily || "sans-serif"}`; // 14px = text-sm
          let widest = 0;
          for (const opt of options) {
            const w = ctx.measureText(opt.label).width;
            if (w > widest) widest = w;
          }
          return widest;
        };
        const H_PADDING = 32; // px-4 left + right
        const SCROLLBAR = 12; // room for the overflow-y scrollbar
        const desiredWidth = measureContentWidth() + H_PADDING + SCROLLBAR;
        const maxWidth = window.innerWidth - rect.left - MARGIN;
        const width = Math.min(Math.max(rect.width, desiredWidth), Math.max(rect.width, maxWidth));

        // Right-align a wider dropdown to the trigger's right edge so it
        // grows leftward toward screen center (the trigger sits near the
        // right edge), then clamp so it never runs off either side.
        let left = rect.left;
        if (width > rect.width) {
          left = rect.right - width;
        }
        left = Math.min(Math.max(MARGIN, left), window.innerWidth - width - MARGIN);

        setDropdownPos({
          top: openUp
            ? Math.max(MARGIN, rect.top - GAP - maxHeight)
            : rect.bottom + GAP,
          left,
          width,
          maxHeight,
        });
      }
    };
    if (open) {
      updatePos();
      window.addEventListener("scroll", updatePos, true);
      window.addEventListener("resize", updatePos);
      return () => {
        window.removeEventListener("scroll", updatePos, true);
        window.removeEventListener("resize", updatePos);
      };
    }
    // `options` is read inside updatePos; `labelsKey` re-runs the effect when
    // the label set changes (e.g. the async mic list resolves while open).
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, labelsKey]);

  const dropdown = open && (
    <div
      ref={dropdownRef}
      className="py-1.5 rounded-xl overflow-y-auto"
      style={{
        position: "fixed",
        top: dropdownPos.top,
        left: dropdownPos.left,
        width: dropdownPos.width,
        maxHeight: dropdownPos.maxHeight,
        zIndex: 10000,
        // Solid, opaque surface so option text is always readable — the
        // backdrop blur is decorative only and must never wash out the list.
        background: "var(--bg-surface)",
        border: "1px solid var(--border-subtle)",
        boxShadow: "0 8px 32px rgba(0,0,0,0.18)",
      }}
    >
      {options.map((opt) => (
        <button
          key={opt.value}
          type="button"
          title={opt.label}
          onClick={() => {
            onChange(opt.value);
            setOpen(false);
          }}
          className={`w-full text-left px-4 py-2.5 text-sm truncate transition-colors focus:outline-none hover:bg-[var(--bg-surface-hover)] ${
            opt.value === value ? "font-semibold" : "font-normal"
          }`}
          style={{
            color: opt.value === value ? "var(--accent)" : "var(--text-primary)",
            background: opt.value === value ? "var(--accent-soft)" : "transparent",
          }}
        >
          {opt.label}
        </button>
      ))}
    </div>
  );

  return (
    <div ref={containerRef} className="mb-5 last:mb-0">
      {label && (
        <label className="block text-xs font-medium tracking-wide mb-2 uppercase" style={{ color: "var(--text-muted)" }}>
          {label}
        </label>
      )}
      <button
        ref={buttonRef}
        type="button"
        disabled={disabled}
        onClick={() => setOpen((v) => !v)}
        className="w-full flex items-center justify-between px-0 py-2.5 text-sm transition-all focus:outline-none disabled:opacity-40"
        style={{
          background: "transparent",
          color: "var(--text-primary)",
          fontFamily: "var(--font-sans)",
          borderBottom: "1px solid var(--border-subtle)",
        }}
        onFocus={(e) => {
          e.currentTarget.style.borderBottomColor = "var(--accent)";
          e.currentTarget.style.boxShadow = "0 1px 0 0 var(--accent)";
        }}
        onBlur={(e) => {
          e.currentTarget.style.borderBottomColor = "var(--border-subtle)";
          e.currentTarget.style.boxShadow = "none";
        }}
      >
        <span className="truncate">{selectedLabel}</span>
        <ChevronDown
          size={16}
          className="shrink-0 transition-transform"
          style={{ color: "var(--text-muted)", transform: open ? "rotate(180deg)" : undefined }}
        />
      </button>

      {dropdown && createPortal(dropdown, document.body)}
    </div>
  );
}

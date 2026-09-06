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
  const [dropdownPos, setDropdownPos] = useState({ top: 0, left: 0, width: 0 });
  const selectedLabel = options.find((o) => o.value === value)?.label ?? placeholder;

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
        setDropdownPos({
          top: rect.bottom + 4,
          left: rect.left,
          width: rect.width,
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
  }, [open]);

  const dropdown = open && (
    <div
      ref={dropdownRef}
      className="py-1.5 rounded-xl overflow-hidden"
      style={{
        position: "fixed",
        top: dropdownPos.top,
        left: dropdownPos.left,
        width: dropdownPos.width,
        zIndex: 10000,
        background: "var(--bg-surface)",
        backdropFilter: "blur(20px) saturate(180%)",
        WebkitBackdropFilter: "blur(20px) saturate(180%)",
        border: "1px solid var(--border-subtle)",
        boxShadow: "0 8px 32px rgba(0,0,0,0.12)",
      }}
    >
      {options.map((opt) => (
        <button
          key={opt.value}
          type="button"
          onClick={() => {
            onChange(opt.value);
            setOpen(false);
          }}
          className={`w-full text-left px-4 py-2.5 text-sm transition-colors focus:outline-none hover:bg-[var(--bg-surface-hover)] ${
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

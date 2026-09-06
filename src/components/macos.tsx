import { useState } from "react";
import type { ReactNode, CSSProperties } from "react";
import { Minus, Plus } from "lucide-react";
import type { LucideIcon } from "lucide-react";

/* ── Sidebar nav item (macOS System Settings style) ─────────────── */
export function NavItem({
  active,
  icon: Icon,
  label,
  onClick,
}: {
  active: boolean;
  icon: LucideIcon;
  label: string;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-current={active ? "page" : undefined}
      className="w-full flex items-center gap-3 px-3 py-2 rounded-lg text-left no-drag transition-all duration-300 ease-apple-spring active:scale-[0.97]"
      style={{
        background: active ? "var(--accent)" : "transparent",
        color: active ? "#ffffff" : "var(--text-primary)",
        fontWeight: active ? 600 : 500,
        boxShadow: active ? "0 1px 3px rgba(0,0,0,0.08)" : "none",
      }}
      onMouseEnter={(e) => {
        if (!active) e.currentTarget.style.background = "var(--bg-surface-hover)";
      }}
      onMouseLeave={(e) => {
        if (!active) e.currentTarget.style.background = "transparent";
      }}
    >
      <span
        className="inline-flex items-center justify-center w-[18px] h-[18px]"
        style={{ color: active ? "#ffffff" : "var(--text-secondary)" }}
      >
        <Icon size={18} strokeWidth={1.75} />
      </span>
      <span className="text-[13px]">{label}</span>
    </button>
  );
}

/* ── Glass card wrapper ─────────────────────────────────────────── */
export function GlassCard({
  children,
  className = "",
  prominent = true,
}: {
  children: ReactNode;
  className?: string;
  prominent?: boolean;
}) {
  return (
    <section
      className={`${prominent ? "glass-prominent" : "glass-regular"} rounded-[22px] p-6 space-y-3 ${className}`}
    >
      {children}
    </section>
  );
}

export function CardHeading({ children }: { children: ReactNode }) {
  return (
    <h2
      className="text-headline-sm text-on-surface font-semibold pb-2 mb-1"
      style={{ borderBottom: "1px solid var(--border-subtle)" }}
    >
      {children}
    </h2>
  );
}

export function SectionLabel({ children }: { children: ReactNode }) {
  return (
    <h2 className="text-label-bold text-on-surface-variant uppercase tracking-wider">{children}</h2>
  );
}

/* ── macOS-style switch (Apple Switch) ───────────────────────────── */
export function AppleSwitch({
  checked,
  onChange,
  disabled,
  ariaLabel,
}: {
  checked: boolean;
  onChange: () => void;
  disabled?: boolean;
  ariaLabel?: string;
}) {
  return (
    <label
      className={`relative inline-flex items-center ${disabled ? "cursor-not-allowed opacity-40" : "cursor-pointer"} no-drag`}
    >
      <input
        type="checkbox"
        className="sr-only"
        checked={checked}
        disabled={disabled}
        onChange={onChange}
        aria-label={ariaLabel}
      />
      <div className="apple-switch">
        <div className="apple-switch-thumb" />
      </div>
    </label>
  );
}

/* ── Stepper (– value +) ─────────────────────────────────────────── */
export function Stepper({
  value,
  onDecrement,
  onIncrement,
  onChange,
  unit = "s",
  min,
  max,
}: {
  value: number;
  onDecrement: () => void;
  onIncrement: () => void;
  onChange?: (v: number) => void;
  unit?: string;
  min?: number;
  max?: number;
}) {
  const [editing, setEditing] = useState(false);
  const [editValue, setEditValue] = useState(String(value));

  const commitEdit = () => {
    setEditing(false);
    const parsed = parseInt(editValue, 10);
    if (!isNaN(parsed) && onChange) {
      const clamped = Math.max(min ?? -Infinity, Math.min(max ?? Infinity, parsed));
      onChange(clamped);
    }
  };

  return (
    <div className="glass-regular rounded-lg p-1 flex items-center">
      <button
        type="button"
        onClick={onDecrement}
        disabled={min !== undefined && value <= min}
        className="w-8 h-8 flex items-center justify-center rounded-md hover:bg-black/5 dark:hover:bg-white/10 transition-colors disabled:opacity-30 no-drag"
        style={{ color: "var(--text-primary)" }}
      >
        <Minus size={18} strokeWidth={2} />
      </button>
      {editing && onChange ? (
        <input
          type="number"
          autoFocus
          value={editValue}
          min={min}
          max={max}
          onChange={(e) => setEditValue(e.target.value)}
          onBlur={commitEdit}
          onKeyDown={(e) => {
            if (e.key === "Enter") commitEdit();
            if (e.key === "Escape") setEditing(false);
          }}
          className="w-16 text-center text-body-md tabular-nums bg-transparent border-none outline-none no-drag"
          style={{ color: "var(--text-primary)" }}
        />
      ) : (
        <button
          type="button"
          onClick={() => {
            if (onChange) {
              setEditValue(String(value));
              setEditing(true);
            }
          }}
          className="w-16 text-center text-body-md tabular-nums no-drag cursor-text"
          style={{ color: "var(--text-primary)", background: "transparent", border: "none" }}
          title={onChange ? "Click to type a value" : undefined}
        >
          {value}
          {unit}
        </button>
      )}
      <button
        type="button"
        onClick={onIncrement}
        disabled={max !== undefined && value >= max}
        className="w-8 h-8 flex items-center justify-center rounded-md hover:bg-black/5 dark:hover:bg-white/10 transition-colors disabled:opacity-30 no-drag"
        style={{ color: "var(--text-primary)" }}
      >
        <Plus size={18} strokeWidth={2} />
      </button>
    </div>
  );
}

/* ── Segmented control (pill with sliding selection) ─────────────── */
export function SegmentedControl<T extends string>({
  value,
  options,
  onChange,
}: {
  value: T;
  options: { value: T; label: string }[];
  onChange: (next: T) => void;
}) {
  return (
    <div className="glass-regular rounded-lg p-1 flex">
      {options.map((opt) => {
        const active = opt.value === value;
        return (
          <button
            key={opt.value}
            type="button"
            onClick={() => onChange(opt.value)}
            className="flex-1 px-3 py-1 rounded-md text-body-md apple-spring no-drag"
            style={{
              background: active ? "var(--bg-surface)" : "transparent",
              color: active ? "var(--text-primary)" : "var(--text-secondary)",
              boxShadow: active ? "0 1px 2px rgba(0,0,0,0.08)" : "none",
              fontWeight: active ? 600 : 500,
            }}
            onMouseEnter={(e) => {
              if (!active) e.currentTarget.style.background = "var(--bg-surface-hover)";
            }}
            onMouseLeave={(e) => {
              if (!active) e.currentTarget.style.background = "transparent";
            }}
          >
            {opt.label}
          </button>
        );
      })}
    </div>
  );
}

/* ── Setting row (label-left / control-right) ────────────────────── */
export function SettingRow({
  title,
  description,
  children,
}: {
  title: string;
  description?: string;
  children: ReactNode;
}) {
  return (
    <div className="flex items-center justify-between gap-6 py-2">
      <div className="min-w-0 flex-1">
        <h3 className="text-body-md font-medium text-on-surface">{title}</h3>
        {description && (
          <p className="text-caption text-on-surface-variant mt-0.5">{description}</p>
        )}
      </div>
      <div className="shrink-0">{children}</div>
    </div>
  );
}

export function RowDivider() {
  // A div with an explicit background (not an <hr> with border-color):
  // UA/preflight border-color fallbacks render unpredictably bright in dark
  // mode, while this always resolves to the subtle theme token.
  return <div aria-hidden className="h-px w-full" style={{ background: "var(--border-subtle)" }} />;
}

/* ── Status pill (Downloaded / Not downloaded / Active) ──────────── */
export function StatusPill({
  tone,
  children,
}: {
  tone: "success" | "muted" | "accent" | "danger";
  children: ReactNode;
}) {
  const styles: Record<"success" | "muted" | "accent" | "danger", CSSProperties> = {
    success: { background: "var(--success-soft)", color: "var(--success)" },
    muted: { background: "var(--bg-surface-hover)", color: "var(--text-secondary)" },
    accent: { background: "var(--accent-soft)", color: "var(--accent)" },
    danger: { background: "var(--danger-soft)", color: "var(--danger)" },
  };
  return (
    <span className="px-2 py-0.5 rounded-full text-label-bold" style={styles[tone]}>
      {children}
    </span>
  );
}

/* ── Kbd chip for hotkey display ─────────────────────────────────── */
export function Kbd({ children }: { children: ReactNode }) {
  return (
    <kbd
      className="inline-flex items-center justify-center min-w-[28px] h-7 px-2 rounded-md font-mono text-[13px] text-on-surface"
      style={{
        background: "var(--bg-surface)",
        border: "1px solid var(--border-subtle)",
        boxShadow: "0 1px 0 rgba(0,0,0,0.04), inset 0 -1px 0 rgba(0,0,0,0.05)",
      }}
    >
      {children}
    </kbd>
  );
}

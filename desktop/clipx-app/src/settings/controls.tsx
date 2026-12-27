import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { ReactNode } from "react";
import { Check, ChevronDown, ChevronRight } from "lucide-react";

// Unbuilt settings are always disabled; only release builds label them.
const SHOW_COMING_SOON = import.meta.env.PROD;

export function Row({
  title,
  hint,
  soon,
  children,
}: {
  title: string;
  hint?: string;
  soon?: boolean;
  children: ReactNode;
}) {
  return (
    <div className={`setting-row${soon ? " is-soon" : ""}`}>
      <div className="setting-text">
        <div className="setting-title">
          {title}
          {soon && SHOW_COMING_SOON && (
            <span className="setting-soon">Coming soon</span>
          )}
        </div>
        {hint && <div className="setting-hint">{hint}</div>}
      </div>
      {children}
    </div>
  );
}

export function Toggle({
  label,
  on,
  disabled,
  onChange,
}: {
  label: string;
  on: boolean;
  disabled?: boolean;
  onChange?: (on: boolean) => void;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-label={label}
      aria-checked={on}
      className={`toggle${on ? " on" : ""}`}
      disabled={disabled}
      onClick={() => onChange?.(!on)}
    >
      <span className="toggle-knob" />
    </button>
  );
}

/** A trigger with a small popover, styled like the history item menus. */
function Flyout({
  label,
  disabled,
  trigger,
  children,
}: {
  label: string;
  disabled?: boolean;
  trigger: ReactNode;
  children: (close: () => void) => ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const [openUp, setOpenUp] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const popRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onPointer = (e: PointerEvent) => {
      if (!rootRef.current?.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation(); // close this menu, not the whole settings window
      setOpen(false);
    };
    document.addEventListener("pointerdown", onPointer);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("pointerdown", onPointer);
      document.removeEventListener("keydown", onKey);
    };
  }, [open]);

  useLayoutEffect(() => {
    if (!open) return setOpenUp(false);
    const root = rootRef.current;
    const pop = popRef.current;
    if (!root || !pop) return;
    const area = root.closest(".settings-content")?.getBoundingClientRect();
    const r = root.getBoundingClientRect();
    const below = (area?.bottom ?? window.innerHeight) - r.bottom;
    const above = r.top - (area?.top ?? 0);
    setOpenUp(below < pop.offsetHeight + 8 && above > below);
  }, [open]);

  return (
    <div className="overflow-menu" ref={rootRef}>
      <button
        type="button"
        className="setting-trigger"
        aria-label={label}
        aria-expanded={open}
        disabled={disabled}
        onClick={() => setOpen((v) => !v)}
      >
        {trigger}
      </button>
      {open && (
        <div
          ref={popRef}
          className={`overflow-menu-popover${openUp ? " up" : ""}`}
        >
          {children(() => setOpen(false))}
        </div>
      )}
    </div>
  );
}

export function Select<T extends string>({
  label,
  value,
  options,
  disabled,
  onChange,
}: {
  label: string;
  value: T;
  options: { value: T; label: string }[];
  disabled?: boolean;
  onChange?: (value: T) => void;
}) {
  return (
    <Flyout
      label={label}
      disabled={disabled}
      trigger={
        <>
          {options.find((o) => o.value === value)?.label}
          <ChevronDown size={14} />
        </>
      }
    >
      {(close) =>
        options.map((o) => (
          <button
            key={o.value}
            type="button"
            className="overflow-menu-item"
            aria-pressed={o.value === value}
            onClick={() => {
              close();
              onChange?.(o.value);
            }}
          >
            <Check size={14} opacity={o.value === value ? 1 : 0} />
            {o.label}
          </button>
        ))
      }
    </Flyout>
  );
}

/** A value with ">": opens a popover with more to set. */
export function Chevron({
  label,
  value,
  disabled,
  children,
}: {
  label: string;
  value: ReactNode;
  disabled?: boolean;
  children?: (close: () => void) => ReactNode;
}) {
  return (
    <Flyout
      label={label}
      disabled={disabled}
      trigger={
        <>
          <span className="setting-value">{value}</span>
          <ChevronRight size={15} />
        </>
      }
    >
      {(close) => children?.(close)}
    </Flyout>
  );
}

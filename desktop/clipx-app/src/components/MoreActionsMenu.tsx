import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { ReactNode } from "react";
import { MoreVertical } from "lucide-react";

export interface MenuAction {
  id: string;
  label: string;
  icon: ReactNode;
  onSelect: () => void;
  disabled?: boolean;
}

export function MoreActionsMenu({
  actions,
  label = "More actions",
}: {
  actions: MenuAction[];
  label?: string;
}) {
  const [open, setOpen] = useState(false);
  const [openUp, setOpenUp] = useState(false);
  const menuRef = useRef<HTMLDivElement>(null);
  const popoverRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;

    const handlePointerDown = (event: PointerEvent) => {
      if (
        menuRef.current &&
        !menuRef.current.contains(event.target as Node)
      ) {
        setOpen(false);
      }
    };

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setOpen(false);
      }
    };

    document.addEventListener("pointerdown", handlePointerDown);
    document.addEventListener("keydown", handleKeyDown);

    return () => {
      document.removeEventListener("pointerdown", handlePointerDown);
      document.removeEventListener("keydown", handleKeyDown);
    };
  }, [open]);

  // Flip upward only when there is not enough room below but more room above.
  useLayoutEffect(() => {
    if (!open) {
      setOpenUp(false);
      return;
    }
    const menu = menuRef.current;
    const popover = popoverRef.current;
    if (!menu || !popover) return;
    const trigger = menu.getBoundingClientRect();
    const scroller = menu.closest(".history-scroll");
    const area = scroller?.getBoundingClientRect();
    const bottomLimit = Math.min(area?.bottom ?? Infinity, window.innerHeight);
    const topLimit = Math.max(area?.top ?? 0, 0);
    const below = bottomLimit - trigger.bottom;
    const above = trigger.top - topLimit;
    setOpenUp(below < popover.offsetHeight + 8 && above > below);
  }, [open]);

  return (
    <div className="overflow-menu" ref={menuRef}>
      <button
        className="icon-button"
        type="button"
        title={label}
        aria-label={label}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen((value) => !value)}
      >
        <MoreVertical size={15} />
      </button>

      {open && (
        <div
          ref={popoverRef}
          className={`overflow-menu-popover${openUp ? " up" : ""}`}
          role="menu"
        >
          {actions.map((action) => (
            <button
              key={action.id}
              className="overflow-menu-item"
              type="button"
              role="menuitem"
              disabled={action.disabled}
              onClick={() => {
                setOpen(false);
                action.onSelect();
              }}
            >
              {action.icon}
              {action.label}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
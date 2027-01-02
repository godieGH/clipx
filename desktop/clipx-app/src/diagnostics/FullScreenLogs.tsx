import { useEffect, useState, type ReactNode } from "react";
import { ArrowLeft, Copy, Trash2 } from "lucide-react";
import { ScrollFade } from "../components/ScrollFade";
import { LogLines, rowToLine, type LogRow } from "./LogLines";
import "./fullscreen.css";

/** The logs filling the app window. Filters are shared with the normal view. */
export function FullScreenLogs({
  rows,
  filters,
  onCopy,
  onClear,
  onClose,
}: {
  rows: LogRow[];
  filters: ReactNode;
  onCopy: (rows: LogRow[]) => void;
  onClear: () => void;
  onClose: () => void;
}) {
  const [query, setQuery] = useState("");
  const [follow, setFollow] = useState(true);
  const needle = query.trim().toLowerCase();
  const shown = needle
    ? rows.filter((r) => rowToLine(r).toLowerCase().includes(needle))
    : rows;

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  return (
    <div
      className="logs-fullscreen"
      role="dialog"
      aria-label="Full screen logs"
    >
      <div
        style={{
          display: "flex",
          flexWrap: "wrap",
          alignItems: "center",
          gap: 8,
        }}
      >
        <button
          type="button"
          className="diagnostics-action-button"
          onClick={onClose}
          title="Close (Esc)"
          aria-label="Close full screen logs"
        >
          <ArrowLeft size={16} aria-hidden="true" />
        </button>
        {filters}
        <input
          type="search"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder="Search or paste an ID"
          aria-label="Search logs"
          style={{ flex: 1, minWidth: 140 }}
        />
        <button
          type="button"
          className="diagnostics-action-button"
          onClick={() => onCopy(shown)}
          title="Copy shown logs"
          aria-label="Copy shown logs"
        >
          <Copy size={16} aria-hidden="true" />
        </button>
        <button
          type="button"
          className="diagnostics-action-button"
          onClick={onClear}
          title="Clear visible log entries (saved log files are kept)"
          aria-label="Clear visible log entries"
        >
          <Trash2 size={16} aria-hidden="true" />
        </button>
      </div>
      {/* Scroll events don't bubble, so they are caught on the way down. */}
      <div
        className="logs-fullscreen-body"
        onScrollCapture={(e) => {
          const el = e.target as HTMLElement;
          setFollow(el.scrollHeight - el.scrollTop - el.clientHeight < 24);
        }}
      >
        <ScrollFade
          className="logs-fullscreen-scroll"
          autoScrollKey={
            follow
              ? `${shown.length}:${shown[shown.length - 1]?.message ?? ""}`
              : undefined
          }
        >
          <LogLines rows={shown} />
        </ScrollFade>
      </div>
      {!follow && (
        <button
          type="button"
          className="word-button"
          onClick={() => setFollow(true)}
        >
          Jump to latest
        </button>
      )}
    </div>
  );
}

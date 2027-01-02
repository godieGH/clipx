import { useEffect, useRef, useState, type ReactNode } from "react";
import { ArrowLeft, Copy, Search, Trash2, X } from "lucide-react";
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
  // Narrow windows only: the search box has taken over the top bar.
  const [searching, setSearching] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);

  // Closing also clears, so no hidden search keeps filtering the logs.
  const closeSearch = () => {
    setSearching(false);
    setQuery("");
  };

  useEffect(() => {
    if (searching) inputRef.current?.focus();
  }, [searching]);
  const needle = query.trim().toLowerCase();
  const shown = needle
    ? rows.filter((r) => rowToLine(r).toLowerCase().includes(needle))
    : rows;

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      if (searching) closeSearch();
      else onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose, searching]);

  return (
    <div
      className="logs-fullscreen"
      role="dialog"
      aria-label="Full screen logs"
    >
      <div className={`logs-fullscreen-bar${searching ? " searching" : ""}`}>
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
        <button
          type="button"
          className="diagnostics-action-button logs-search-open"
          onClick={() => setSearching(true)}
          title="Search logs"
          aria-label="Search logs"
        >
          <Search size={16} aria-hidden="true" />
        </button>
        <input
          ref={inputRef}
          className="logs-search-input"
          type="search"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder="Search logs"
          aria-label="Search logs"
        />
        <button
          type="button"
          className="diagnostics-action-button logs-search-close"
          onClick={closeSearch}
          title="Close search (Esc)"
          aria-label="Close search"
        >
          <X size={16} aria-hidden="true" />
        </button>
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

import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type LogLevel = "ERROR" | "WARN" | "INFO" | "DEBUG";

export interface LogEntry {
  seq: number;
  timeMs: number;
  level: LogLevel;
  target: string;
  message: string;
}

const MAX_ENTRIES = 1000;
const RANK: Record<LogLevel, number> = { ERROR: 0, WARN: 1, INFO: 2, DEBUG: 3 };

export function formatEntries(entries: LogEntry[], level: LogLevel): string[] {
  return entries
    .filter((e) => RANK[e.level] <= RANK[level])
    .map((e) => {
      const time = new Date(e.timeMs).toLocaleTimeString([], { hour12: false });
      const target = e.target.replace(/^clipx_core::/, "");
      return `${time} ${e.level.padEnd(5)} ${target}: ${e.message}`;
    });
}

/** The core's live log feed. `live` is false while the core can't be reached. */
export function useLiveLogs(active: boolean) {
  const [entries, setEntries] = useState<LogEntry[]>([]);
  const [live, setLive] = useState(false);
  const session = useRef(0);
  // Advanced only by responses, so entries a lagging push skipped are refetched.
  const cursor = useRef(0);
  const cleared = useRef(0);
  const pending = useRef<LogEntry[]>([]);

  const flush = useCallback(() => {
    if (!pending.current.length) return;
    const incoming = pending.current;
    pending.current = [];
    setEntries((previous) => {
      const bySeq = new Map(previous.map((e) => [e.seq, e]));
      for (const e of incoming) {
        if (e.seq > cleared.current) bySeq.set(e.seq, e);
      }
      return [...bySeq.values()]
        .sort((a, b) => a.seq - b.seq)
        .slice(-MAX_ENTRIES);
    });
  }, []);

  useEffect(() => {
    if (!active) return;
    let stopped = false;

    // Repeating this resubscribes after a core restart or reconnect.
    const sync = async () => {
      try {
        const feed = await invoke<{ sessionId: number; entries: LogEntry[] }>(
          "diagnostics_subscribe",
          { sessionId: session.current, afterSeq: cursor.current },
        );
        if (stopped) return;
        if (feed.sessionId !== session.current) {
          session.current = feed.sessionId;
          cursor.current = 0;
          cleared.current = 0;
          pending.current = [];
          setEntries([]);
        }
        const last = feed.entries[feed.entries.length - 1];
        if (last) cursor.current = Math.max(cursor.current, last.seq);
        pending.current.push(...feed.entries);
        setLive(true);
      } catch (error) {
        console.debug("ClipX: live logs unavailable", error);
        if (!stopped) setLive(false);
      }
    };

    const listening = listen<LogEntry>("diagnostic-log", (event) => {
      pending.current.push(event.payload);
    });
    void listening.then(sync);
    const poll = window.setInterval(() => void sync(), 2000);
    // Batched, so a burst of DEBUG lines doesn't re-render once per line.
    const paint = window.setInterval(flush, 250);

    return () => {
      stopped = true;
      window.clearInterval(poll);
      window.clearInterval(paint);
      void listening.then((unlisten) => unlisten());
      invoke("diagnostics_unsubscribe").catch(() => {});
    };
  }, [active, flush]);

  const clear = useCallback(async () => {
    const lastSeq = await invoke<number>("diagnostics_clear");
    cleared.current = lastSeq;
    cursor.current = Math.max(cursor.current, lastSeq);
    pending.current = pending.current.filter((e) => e.seq > lastSeq);
    setEntries((previous) => previous.filter((e) => e.seq > lastSeq));
  }, []);

  return { entries, live, clear };
}

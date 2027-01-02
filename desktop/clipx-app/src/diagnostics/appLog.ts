import { useEffect, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { LogEntry, LogLevel } from "./useLiveLogs";

export type LogSource = "core" | "app" | "all";

let entries: LogEntry[] = [];
let seq = 0;
const listeners = new Set<() => void>();

export function appLog(
  level: LogLevel,
  message: string,
  target = "clipx_app::ui",
  timeMs = Date.now(),
) {
  // Negative seq: never collides with the core's numbering.
  entries = [
    ...entries.slice(-999),
    { seq: --seq, timeMs, level, target, message },
  ];
  queueMicrotask(() => listeners.forEach((l) => l()));
}

export function clearAppLogs() {
  entries = [];
  listeners.forEach((l) => l());
}

export function useAppLogs() {
  // Collects what the Rust side of the app has logged since the last poll.
  useEffect(() => {
    const poll = window.setInterval(() => {
      invoke<Omit<LogEntry, "seq">[]>("diagnostics_app_logs")
        .then((rows) =>
          rows.forEach((r) => appLog(r.level, r.message, r.target, r.timeMs)),
        )
        .catch(() => {});
    }, 1000);
    return () => window.clearInterval(poll);
  }, []);

  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => entries,
  );
}

/** Records the webview's console calls and uncaught errors. */
export function captureAppLogs() {
  const levels = { error: "ERROR", warn: "WARN", info: "INFO", debug: "DEBUG" } as const;
  for (const name of Object.keys(levels) as (keyof typeof levels)[]) {
    const original = console[name].bind(console);
    console[name] = (...args: unknown[]) => {
      original(...args);
      appLog(levels[name], args.map(String).join(" "));
    };
  }
  window.addEventListener("error", (e) => appLog("ERROR", e.message));
  window.addEventListener("unhandledrejection", (e) => appLog("ERROR", String(e.reason)));
}

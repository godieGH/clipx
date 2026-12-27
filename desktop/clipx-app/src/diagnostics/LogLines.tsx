import { Fragment } from "react";
import type { LogEntry, LogLevel } from "./useLiveLogs";
import "./logs.css";

export interface LogRow {
  at: Date | null;
  level: string | null;
  target: string;
  message: string;
}

const RANK: Record<LogLevel, number> = { ERROR: 0, WARN: 1, INFO: 2, DEBUG: 3 };
const FILE_LINE =
  /^(\d{4}-\d\d-\d\dT[\d:.]+Z)\s+(ERROR|WARN|INFO|DEBUG|TRACE)\s+(.*)$/;

export function liveRows(entries: LogEntry[], level: LogLevel): LogRow[] {
  return entries
    .filter((e) => RANK[e.level] <= RANK[level])
    .map((e) => ({
      at: new Date(e.timeMs),
      level: e.level,
      target: `${e.target.replace(/^clipx_core::/, "")}:`,
      message: e.message,
    }));
}

/** Lines from the saved log file; anything unrecognised is kept as it is. */
export function fileRows(lines: string[]): LogRow[] {
  return lines.map((line) => {
    const match = FILE_LINE.exec(line);
    if (!match) return { at: null, level: null, target: "", message: line };
    const [, stamp, level, rest] = match;
    return { at: new Date(stamp), level, target: "", message: rest };
  });
}

const two = (n: number) => String(n).padStart(2, "0");
const clock = (d: Date) =>
  `${two(d.getHours())}:${two(d.getMinutes())}:${two(d.getSeconds())}`;

/** For copied reports: local time with the date and the offset. */
function stamp(d: Date): string {
  const offset = -d.getTimezoneOffset();
  const abs = Math.abs(offset);
  const date = `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;
  const zone = `${offset < 0 ? "-" : "+"}${two(Math.floor(abs / 60))}:${two(abs % 60)}`;
  return `${date}T${clock(d)}${zone}`;
}

export function rowToLine(row: LogRow): string {
  return [
    row.at && stamp(row.at),
    row.level?.padEnd(5),
    row.target,
    row.message,
  ]
    .filter(Boolean)
    .join(" ");
}

const dayOf = (at: Date | null) =>
  at?.toLocaleDateString([], {
    weekday: "short",
    day: "numeric",
    month: "short",
    year: "numeric",
  });

export function LogLines({ rows }: { rows: LogRow[] }) {
  if (!rows.length) {
    return (
      <pre className="diagnostics-log">
        No visible log entries. New events will appear here.
      </pre>
    );
  }
  return (
    <pre className="diagnostics-log">
      {rows.map((row, i) => {
        const day = dayOf(row.at);
        return (
          <Fragment key={i}>
            {day && day !== dayOf(rows[i - 1]?.at ?? null) && (
              <div className="log-day">{day}</div>
            )}
            <div
              className={`log-row log-row--${row.level?.toLowerCase() ?? "plain"}`}
            >
              {row.at && <span className="log-muted">{clock(row.at)} </span>}
              {row.level && (
                <span className="log-level">{row.level.padEnd(5)} </span>
              )}
              {row.target && <span className="log-muted">{row.target} </span>}
              {row.message}
            </div>
          </Fragment>
        );
      })}
    </pre>
  );
}

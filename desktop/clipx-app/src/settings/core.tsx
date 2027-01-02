import { useCallback, useEffect, useState } from "react";
import { invoke } from "../diagnostics/invoke";
import { showToast } from "../components/toast";
import { Chevron, Select, Toggle } from "./controls";

export type CoreValues = {
  auto_share: boolean;
  images_as_files: boolean;
  inline_image_limit_mib: number;
  history_limit: number;
  detect_links: boolean;
  file_offer_ttl_hours: number;
  max_concurrent_downloads: number;
  upload_window: number;
  port: number;
};

type Reply = { settings: CoreValues; restartRequired: boolean };
type ActionReply<T> = { message: string; data: T };
type Usage = {
  history_bytes: number;
  offers_bytes: number;
  incoming_bytes: number;
  logs_bytes: number;
};

const fail = (e: unknown) => showToast(`${e}`, { variant: "error" });

/** The settings the core enforces. Null until read. */
export function useCoreSettings() {
  const [reply, setReply] = useState<Reply | null>(null);
  const change = useCallback((patch: Partial<CoreValues> | null) => {
    invoke<Reply>("core_settings", { patch }).then(setReply).catch(fail);
  }, []);
  useEffect(() => change(null), [change]);
  return {
    values: reply?.settings ?? null,
    restartRequired: reply?.restartRequired ?? false,
    change,
    reload: () => change(null),
  };
}

export type CoreSettings = ReturnType<typeof useCoreSettings>;

type NumberKey = {
  [K in keyof CoreValues]: CoreValues[K] extends number ? K : never;
}[keyof CoreValues];
type FlagKey = Exclude<keyof CoreValues, NumberKey>;

export function CoreToggle({
  core,
  name,
  label,
}: {
  core: CoreSettings;
  name: FlagKey;
  label: string;
}) {
  return (
    <Toggle
      label={label}
      on={!!core.values?.[name]}
      disabled={!core.values}
      onChange={(on) => core.change({ [name]: on })}
    />
  );
}

export function CoreSelect({
  core,
  name,
  label,
  choices,
  unit = "",
}: {
  core: CoreSettings;
  name: NumberKey;
  label: string;
  choices: number[];
  unit?: string;
}) {
  const current = core.values?.[name];
  // A value set elsewhere still shows, even if it isn't one of the choices.
  const all =
    current === undefined || choices.includes(current)
      ? choices
      : [...choices, current].sort((a, b) => a - b);
  return (
    <Select
      label={label}
      value={String(current ?? "")}
      options={all.map((n) => ({ value: String(n), label: `${n}${unit}` }))}
      disabled={!core.values}
      onChange={(value) => core.change({ [name]: Number(value) })}
    />
  );
}

export function PortControl({ core }: { core: CoreSettings }) {
  const [text, setText] = useState("");
  return (
    <Chevron
      label="Port"
      value={core.values?.port ?? "…"}
      disabled={!core.values}
    >
      {(done) => (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            core.change({ port: Number(text) });
            setText("");
            done();
          }}
        >
          <input
            className="guidance-input"
            type="number"
            min={1024}
            max={65535}
            required
            placeholder="1024 to 65535"
            value={text}
            onChange={(e) => setText(e.target.value)}
          />
          <button type="submit" className="overflow-menu-item">
            Save
          </button>
        </form>
      )}
    </Chevron>
  );
}

/** A destructive action: the second press confirms. */
export function ActionButton({
  action,
  text,
  onDone,
}: {
  action: "reset_identity" | "clear_transfer_data";
  text: string;
  onDone?: () => void;
}) {
  const [confirming, setConfirming] = useState(false);
  const [running, setRunning] = useState(false);
  const press = async () => {
    if (!confirming) return setConfirming(true);
    setConfirming(false);
    setRunning(true);
    try {
      const reply = await invoke<ActionReply<null>>("core_run_action", {
        action,
      });
      showToast(reply.message);
      onDone?.();
    } catch (e) {
      fail(e);
    } finally {
      setRunning(false);
    }
  };
  return (
    <button
      type="button"
      className="word-button critical"
      disabled={running}
      onClick={press}
      onBlur={() => setConfirming(false)}
    >
      {confirming ? "Confirm" : text}
    </button>
  );
}

const size = (bytes: number) =>
  bytes < 1024 * 1024
    ? `${Math.ceil(bytes / 1024)} KB`
    : `${(bytes / (1024 * 1024)).toFixed(1)} MB`;

/** `refresh` changes when the numbers should be read again. */
export function StorageUsage({ refresh }: { refresh: string }) {
  const [usage, setUsage] = useState<Usage | null>(null);
  const [cleared, setCleared] = useState(0);
  useEffect(() => {
    invoke<ActionReply<Usage>>("core_run_action", { action: "storage_usage" })
      .then((reply) => setUsage(reply.data))
      .catch((e) => console.debug("Clipx: storage usage", e));
  }, [refresh, cleared]);
  const clearLogs = () =>
    invoke("core_run_action", { action: "clear_logs" })
      .then(() => setCleared((n) => n + 1))
      .catch((e) => console.warn("Clipx: clear logs", e));
  const total =
    usage &&
    usage.history_bytes +
      usage.offers_bytes +
      usage.incoming_bytes +
      usage.logs_bytes;
  return (
    <Chevron
      label="Storage usage"
      value={total === null ? "…" : size(total)}
      disabled={!usage}
    >
      {() =>
        usage && (
          <>
            {[
              ["Clipboard history", usage.history_bytes],
              ["Offered files", usage.offers_bytes],
              ["Unfinished downloads", usage.incoming_bytes],
              ["Logs", usage.logs_bytes],
            ].map(([name, bytes]) => (
              <div key={name} className="overflow-menu-item">
                {name}: {size(bytes as number)}
              </div>
            ))}
            <button
              type="button"
              className="overflow-menu-item"
              onClick={clearLogs}
            >
              Clear logs
            </button>
          </>
        )
      }
    </Chevron>
  );
}

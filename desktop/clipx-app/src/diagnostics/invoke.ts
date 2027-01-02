import { invoke as tauriInvoke, type InvokeArgs } from "@tauri-apps/api/core";
import { appLog } from "./appLog";

let calls = 0;

/** `invoke` that logs each command's outcome and duration, never its arguments. */
export async function invoke<T>(command: string, args?: InvokeArgs): Promise<T> {
  if (command.startsWith("diagnostics_")) return tauriInvoke<T>(command, args);
  const id = ++calls;
  const polled = command.startsWith("get_");
  const started = performance.now();
  const took = () => `${Math.round(performance.now() - started)}ms`;
  if (!polled) appLog("DEBUG", `command #${id} ${command} started`);
  try {
    const result = await tauriInvoke<T>(command, args);
    if (!polled) appLog("DEBUG", `command #${id} ${command} ok in ${took()}`);
    return result;
  } catch (error) {
    appLog("WARN", `command #${id} ${command} failed in ${took()}: ${String(error)}`);
    throw error;
  }
}

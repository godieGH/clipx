// UI-only preferences. Anything the core needs belongs in core settings instead.
import { setTheme } from "@tauri-apps/api/app";
import { emit, listen } from "@tauri-apps/api/event";

export type ThemeChoice = "system" | "light" | "dark";

export interface Prefs {
  theme: ThemeChoice;
  accent: string;
  keepNotificationsOnTop: boolean;
  notificationSounds: boolean;
  /** Ask for the 5 GHz band when starting a hotspot, where the PC allows it. */
  hotspot5ghz: boolean;
  /** Wi-Fi Direct P2P. Off unless the user turns it on. */
  wifiDirectP2p: boolean;
}

export const DEFAULT_ACCENT = "#396cd8";

export const ACCENTS = [
  { name: "Blue", value: DEFAULT_ACCENT },
  { name: "Pink", value: "#c2407a" },
  { name: "Purple", value: "#7c5cd6" },
  { name: "Teal", value: "#0f8f83" },
  { name: "Orange", value: "#c2620f" },
];

const KEY = "clipx-prefs";
const DEFAULTS: Prefs = {
  theme: "system",
  accent: DEFAULT_ACCENT,
  keepNotificationsOnTop: true,
  notificationSounds: true,
  hotspot5ghz: false,
  wifiDirectP2p: false,
};

export function loadPrefs(): Prefs {
  try {
    return { ...DEFAULTS, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
  } catch {
    return DEFAULTS;
  }
}

export function savePrefs(patch: Partial<Prefs>): Prefs {
  const next = { ...loadPrefs(), ...patch };
  try {
    localStorage.setItem(KEY, JSON.stringify(next));
  } catch {
    // Storage unavailable: the choice lasts until the app closes.
  }
  return next;
}

function paintAccent(accent: string) {
  document.documentElement.style.setProperty("--accent", accent);
}

export async function applyTheme(theme: ThemeChoice) {
  await setTheme(theme === "system" ? null : theme);
}

export async function applyAccent(accent: string) {
  paintAccent(accent);
  await emit("accent-changed", accent); // reaches the notification window
}

/** Called once per window, before React renders. */
export function initAppearance(isMainWindow: boolean) {
  const prefs = loadPrefs();
  paintAccent(prefs.accent);
  listen<string>("accent-changed", (e) => paintAccent(e.payload)).catch(() => {});
  if (isMainWindow) {
    applyTheme(prefs.theme).catch((e) => console.debug("Clipx: theme", e));
  }
}

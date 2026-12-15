export type DeviceType = "windows" | "android" | "linux" | "macos" | "ios";
export type ConnectionState =
  | "connected"
  | "connecting"
  | "disconnected"
  | "unavailable";
export type PairingState = "idle" | "requesting";
export type Screen = "devices" | "sync" | "history" | "diagnostics";

export type CurrentClipboard = {
  kind: "text" | "rich_text" | "image";
  text: string;
  html?: string;
  width?: number;
  height?: number;
  rgba?: number[];
};

export type SendContent =
  | {
      source: "clipboard";
      clipboard: CurrentClipboard;
    }
  | {
      source: "written";
      text: string;
    };

export interface PairedDevice {
  fingerprint: string;
  name: string;
  deviceType: DeviceType;
  connection: ConnectionState;
  ipAddress: string;
  wsPort: number;
  autoConnect: boolean;
  /** Auto-send clipboard changes to this device (on by default). */
  autoSend: boolean;
  /** Bitmask of kinds auto-send may send: 1 text, 2 image, 4 file, 8 link. */
  sendKinds: number;
}

export interface AvailableDevice {
  fingerprint: string;
  name: string;
  deviceType: DeviceType;
  pairing: PairingState;
}

export interface PickedFile {
  path: string;
  name: string;
  size: number;
  mimeType: string;
}

export interface ClipItem {
  id: string;
  fileId?: string | null;
  content: string;
  sourceDevice: string;
  receivedAt: number;
  kind: "text" | "rich_text" | "image" | "file" | "link";
  html?: string | null;
  fileName?: string | null;
  mimeType?: string | null;
  fileSize?: number;
  fileExpiresAtMs?: number;
  fileDownloaded?: boolean;
  localFilePath?: string | null;
}

export interface TransferProgress {
  done: number;
  total: number;
  state: string;
  message: string;
}

// Mirrors clipx.PairingEvent — state is the raw proto3 enum ordinal
// (0 = STARTED, 1 = FAILED, 2 = SUCCEEDED), since prost serializes
// proto3 enum fields as plain integers.
export interface PairingEventPayload {
  device_id: string;
  state: 0 | 1 | 2;
  message: string;
}
export const PAIRING_STATE = { STARTED: 0, FAILED: 1, SUCCEEDED: 2 } as const;

export interface OwnIdentity {
  name: string;
  fingerprint: string;
  deviceType: string;
  wsPort: number;
  ipAddress: string;
}

export interface DiagnosticSnapshot {
  appVersion: string;
  coreStatus: string;
  logDirectory: string;
  latestLogFile: string | null;
  recentLogs: string[];
}

export const OWN_IDENTITY: OwnIdentity = {
  name: "Clipx Laptop",
  fingerprint: "",
  deviceType: "unknown",
  wsPort: 0,
  ipAddress: "0.0.0.0",
};

export const COLLAPSE_THRESHOLD = 4;

// ---- Network guidance (from the core's network controller) -----------------

export type GuidanceLinkKind =
  | "ethernet"
  | "wifi"
  | "wifi_direct"
  | "other";

export type NetworkGuidance = {
  state: "none" | "noNetwork" | "quietNetwork" | "hosting";
  canEnableWifi: boolean;
  canHostGroup: boolean;
  canJoinNetwork: boolean;
  links: { name: string; kind: GuidanceLinkKind }[];
  /** The action in progress, or "". */
  busy: "" | "enable_wifi" | "start_group" | "stop_group" | "join";
  lastError: string;
  /** Wi-Fi was turned on, but no network appeared in time. */
  wifiOnNoNetwork: boolean;
  /** Wi-Fi was just turned on and the core is waiting for a network. */
  waitingForNetwork: boolean;
  /** Clipx already hosts a group, so its details can be shown again. */
  groupExists: boolean;
  /** Join details of the network ClipX hosts. Empty unless hosting. */
  hostedSsid: string;
  hostedPassphrase: string;
};

export type NetworkActionName =
  | "enable_wifi"
  | "start_group"
  | "stop_group"
  | "join"
  | "show_group"
  | "hide_group";

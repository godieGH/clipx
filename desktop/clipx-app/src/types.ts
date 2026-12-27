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

// ---- Network guidance (facts from the core's network controller) -----------
// The core reports what it observed. How that looks on screen is up to the UI.

export type GuidanceLinkKind = "ethernet" | "wifi" | "wifi_direct" | "other";

export type NetworkGuidance = {
  wifiRadio: "unknown" | "on" | "off" | "unavailable";
  /** How turning Wi-Fi on went. */
  wifiFlow: "idle" | "enabling" | "waiting" | "connected" | "notConnected";
  /** No usable network for longer than the settle window. */
  noNetwork: boolean;
  /** Usable networks, but no Clipx device was heard on them. */
  quietNetwork: boolean;
  /** Joining another Wi-Fi network would replace the current connection. */
  joinMayDisconnect: boolean;
  links: { name: string; kind: GuidanceLinkKind }[];
  canEnableWifi: boolean;
  canStartGroup: boolean;
  canStartHotspot: boolean;
  /** The hotspot can be asked for the 5 GHz band right now. */
  canChooseHotspotBand: boolean;
  canJoinNetwork: boolean;
  /** The action in progress, or "". */
  busy: "" | NetworkActionName;
  lastError: string;
  /** Clipx shares a network of its own. */
  groupExists: boolean;
  /** Its join details, for as long as `groupExists`. */
  hostedSsid: string;
  hostedPassphrase: string;
  canWifiDirectP2p: boolean;
  /** A Wi-Fi Direct search is running. */
  p2pActive: boolean;
};

export type NetworkActionName =
  | "enable_wifi"
  | "start_group"
  | "start_hotspot"
  | "stop_group"
  | "join"
  | "start_p2p"
  | "stop_p2p"
  | "disconnect_p2p";

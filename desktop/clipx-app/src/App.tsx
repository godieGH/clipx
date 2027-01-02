import {
  currentMonitor,
  Effect,
  getCurrentWindow,
  PhysicalPosition,
} from "@tauri-apps/api/window";
// imports
import { anchorOf } from "./components/Popover";
import type { Anchor } from "./components/Popover";
import "./styles/index.css"; // replaces import "./App.css";
import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "./diagnostics/invoke";
import { listen } from "@tauri-apps/api/event";
import {
  ArrowLeft,
  Bell,
  CircleHelp,
  ClipboardPaste,
  Copy,
  File as FileIcon,
  FileText,
  FolderOpen,
  History,
  Image as ImageIcon,
  Link2,
  MonitorSmartphone,
  PencilLine,
  Send,
  Settings,
  Trash2,
  Type,
  Upload,
  X,
} from "lucide-react";
import { useLiveLogs } from "./diagnostics/useLiveLogs";
import {
  fileRows,
  liveRows,
  LogLines,
  rowToLine,
} from "./diagnostics/LogLines";
import type { LogLevel } from "./diagnostics/useLiveLogs";
import { FullScreenLogs } from "./diagnostics/FullScreenLogs";
import { Maximize2 } from "lucide-react";
import { clearAppLogs, useAppLogs, type LogSource } from "./diagnostics/appLog";
import { Select } from "./settings/controls";
import { SettingsWindow } from "./settings/SettingsWindow";
import { loadPrefs } from "./settings/prefs";
import { showToast, subscribeToast, ToastState } from "./components/toast";
import { Toast } from "./components/Toast.tsx";
import { ScrollFade, ScrollFadeTextarea } from "./components/ScrollFade";
import {
  AvailableRow,
  DeviceDetail,
  DeviceIdentity,
  EmptyState,
  PairedRow,
} from "./components/DeviceParts";
import { ClipRow, CollapsibleList } from "./components/ClipParts";
import { NetworkGuidanceCards } from "./components/NetworkGuidanceCards";
import { P2pCard } from "./components/P2pCard";
import {
  FirewallCard,
  HelpPanel,
  useFirewallGuidance,
} from "./components/HelpPanel";
import type { HelpTopicId } from "./components/HelpPanel";
import { OWN_IDENTITY, PAIRING_STATE } from "./types";
import type {
  AvailableDevice,
  ClipItem,
  DeviceType,
  DiagnosticSnapshot,
  NetworkActionName,
  NetworkGuidance,
  OwnIdentity,
  PairedDevice,
  PairingEventPayload,
  PickedFile,
  Screen,
  TransferProgress,
  SendContent,
} from "./types";
import { formatDataSize, looksLikeLink, visibleDiagnosticLogs } from "./utils";

function App() {
  const appWindow = getCurrentWindow();
  const [screen, setScreen] = useState<Screen>("devices");
  const [paired, setPaired] = useState<PairedDevice[]>([]);
  const [available, setAvailable] = useState<AvailableDevice[]>([]);
  const [guidance, setGuidance] = useState<NetworkGuidance | null>(null);
  const [history, setHistory] = useState<ClipItem[]>([]);
  const [showIdentity, setShowIdentity] = useState(false);
  const [showIdentityDisabled, setShowIdentityDisabled] = useState(true);
  const [detailFingerprint, setDetailFingerprint] = useState<string | null>(
    null,
  );
  const [sendContent, setSendContent] = useState<SendContent | null>(null);
  // "Send as link": the receiving device shows the text as a link with an Open
  // action instead of copying it. Only available when the text is a valid web link.
  const [sendAsLink, setSendAsLink] = useState(false);
  const linkableText =
    sendContent?.source === "written"
      ? sendContent.text
      : sendContent?.source === "clipboard" &&
          sendContent.clipboard.kind !== "image"
        ? sendContent.clipboard.text
        : null;
  const canSendAsLink = linkableText !== null && looksLikeLink(linkableText);
  useEffect(() => {
    if (!canSendAsLink) setSendAsLink(false);
  }, [canSendAsLink]);

  const [editingText, setEditingText] = useState(false);
  const [textDraft, setTextDraft] = useState("");
  const [outgoingFiles, setOutgoingFiles] = useState<PickedFile[]>([]);
  const outgoingRef = useRef<PickedFile[]>([]);
  useEffect(() => {
    outgoingRef.current = outgoingFiles;
  }, [outgoingFiles]);
  const [isFileDragActive, setIsFileDragActive] = useState(false);
  // Devices picked on the Send screen. Empty means every connected device.
  const [sendTargets, setSendTargets] = useState<string[]>([]);
  // Device row a file is currently being dragged over (devices screen).
  const [dropTargetFp, setDropTargetFp] = useState<string | null>(null);
  const pairedRef = useRef<PairedDevice[]>([]);
  useEffect(() => {
    pairedRef.current = paired;
  }, [paired]);
  const [downloadProgress, setDownloadProgress] = useState<
    Record<string, TransferProgress>
  >({});
  const [nowMs, setNowMs] = useState(() => Date.now());
  const [sendingReadyItems, setSendingReadyItems] = useState(false);
  const [diagnostics, setDiagnostics] = useState<DiagnosticSnapshot | null>(
    null,
  );
  const [diagnosticsClearMarker, setDiagnosticsClearMarker] = useState<
    string | null
  >(null);
  const [diagnosticsError, setDiagnosticsError] = useState<string | null>(null);

  const [toasts, setToasts] = useState<ToastState[]>([]);
  const [ownIdentity, setOwnIdentity] = useState<OwnIdentity>(OWN_IDENTITY);
  const [settingsAnchor, setSettingsAnchor] = useState<Anchor | null>(null);
  const [showSettings, setShowSettings] = useState(false);
  // Moving to another screen (title bar or tray) leaves settings.
  useEffect(() => setShowSettings(false), [screen]);
  useEffect(() => {
    invoke("nc_set_keep_on_top", {
      enabled: loadPrefs().keepNotificationsOnTop,
    }).catch(() => {});
  }, []);
  const [identityAnchor, setIdentityAnchor] = useState<Anchor | null>(null);
  const [detailAnchor, setDetailAnchor] = useState<Anchor | null>(null);

  function handleOpenDetail(fingerprint: string, anchor: Anchor | null) {
    setDetailAnchor(anchor);
    setDetailFingerprint(fingerprint);
  }

  useEffect(() => {
    // Mica is the lightweight native backdrop for Windows 11. Other platforms
    // keep the existing opaque page background, and Windows chooses its own
    // solid fallback when transparency is disabled or the system requires it.
    if (!navigator.userAgent.includes("Windows")) return;

    let cancelled = false;
    getCurrentWindow()
      .setEffects({ effects: [Effect.Mica] })
      .then(() => {
        if (!cancelled) {
          document.documentElement.classList.add("window-material-active");
        }
      })
      .catch((error: unknown) => {
        if (cancelled) return;
        document.documentElement.classList.remove("window-material-active");
        // Unsupported Windows versions/graphics environments must not prevent
        // startup; the ordinary theme background remains in place.
        console.debug(
          "Clipx: native Mica unavailable; keeping the solid background.",
          error,
        );
      });

    return () => {
      cancelled = true;
      document.documentElement.classList.remove("window-material-active");
    };
  }, []);

  useEffect(() => subscribeToast(setToasts), []);

  const [notifBadge, setNotifBadge] = useState({ unread: 0, waiting: 0 });
  useEffect(() => {
    let cancelled = false;
    invoke<{ unread: number; waiting: number }>("nc_badge")
      .then((badge) => {
        if (!cancelled) setNotifBadge(badge);
      })
      .catch(() => {});
    const unlisten = listen<{ unread: number; waiting: number }>(
      "nc-badge",
      ({ payload }) => setNotifBadge(payload),
    );
    return () => {
      cancelled = true;
      void unlisten.then((off) => off());
    };
  }, []);

  useEffect(() => {
    const timer = window.setInterval(() => setNowMs(Date.now()), 30_000);
    return () => window.clearInterval(timer);
  }, []);

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    appWindow
      .onDragDropEvent((event) => {
        if (cancelled) return;
        const p = event.payload;
        // The device row under the pointer (devices screen only).
        const deviceAt = (): string | null => {
          if (screen !== "devices" || !("position" in p)) return null;
          const dpr = window.devicePixelRatio || 1;
          const el = document.elementFromPoint(
            p.position.x / dpr,
            p.position.y / dpr,
          );
          return (
            el?.closest<HTMLElement>("[data-device-fp]")?.dataset.deviceFp ??
            null
          );
        };
        if (p.type === "enter" || p.type === "over") {
          if (screen === "devices") setDropTargetFp(deviceAt());
          else if (screen === "sync") setIsFileDragActive(true);
        } else if (p.type === "leave") {
          setDropTargetFp(null);
          setIsFileDragActive(false);
        } else if (p.type === "drop") {
          const fp = deviceAt();
          setDropTargetFp(null);
          setIsFileDragActive(false);
          const paths = p.paths ?? [];
          if (!paths.length) return;
          if (screen === "devices") {
            // Dropped on a device: send straight to that device.
            if (fp) void sendDroppedToDevice(fp, paths);
            return;
          }
          if (screen !== "sync") return;
          invoke<PickedFile[]>("get_dropped_files", { paths })
            .then((files) => addPickedFiles(files))
            .catch((e) => showToast(`${e}`, { variant: "error" }));
        }
      })
      .then((off) => {
        unlisten = off;
      })
      .catch(() => {});
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [appWindow, screen]);

  const refreshPaired = useCallback(async () => {
    try {
      const result: PairedDevice[] = await invoke("get_paired_devices");
      setPaired(result);
      setAvailable((prev) => {
        const pairedIds = new Set(result.map((d) => d.fingerprint));
        return prev.filter((d) => !pairedIds.has(d.fingerprint));
      });
    } catch (e) {
      showToast(`${e}`, { variant: "error" });
    }
  }, []);

  // The core's network controller says when the user needs guidance (no
  // network, or a network with nobody on it). It only pushes "it changed";
  // the details, which can include a hosted network's password, are fetched.
  const refreshGuidance = useCallback(async () => {
    try {
      setGuidance(await invoke<NetworkGuidance>("get_network_guidance"));
    } catch (e) {
      console.error("failed to read network guidance", e);
    }
  }, []);

  const handleNetworkAction = useCallback(
    async (
      action: NetworkActionName,
      credentials?: { ssid: string; passphrase: string },
      options?: { fiveGhz?: boolean },
    ) => {
      try {
        await invoke("network_action", {
          action,
          ssid: credentials?.ssid,
          passphrase: credentials?.passphrase,
          fiveGhz: options?.fiveGhz,
        });
      } catch (e) {
        // Refused (not supported, another action running, ...).
        showToast(`${e}`, { variant: "error" });
      }
      void refreshGuidance();
    },
    [refreshGuidance],
  );

  const refreshAvailable = useCallback(async () => {
    try {
      const result: {
        fingerprint: string;
        name: string;
        deviceType: DeviceType;
      }[] = await invoke("get_available_devices");
      setAvailable((prev) => {
        setShowIdentityDisabled(false);
        const requesting = new Set(
          prev
            .filter((d) => d.pairing === "requesting")
            .map((d) => d.fingerprint),
        );
        return result.map((d) => ({
          ...d,
          pairing: requesting.has(d.fingerprint) ? "requesting" : "idle",
        }));
      });
    } catch (e) {
      showToast(`${e}`, { variant: "error" });
      setShowIdentityDisabled(true);
    }
  }, []);

  // Entries removed in the UI whose deletion is still waiting out the undo
  // window. refreshHistory hides them so a core event can't bring them back.
  const pendingRemovals = useRef<Set<string>>(new Set());

  const refreshHistory = useCallback(async () => {
    try {
      const result: ClipItem[] = await invoke("get_clipboard_history", {
        limit: null,
      });
      setHistory(result.filter((i) => !pendingRemovals.current.has(i.id)));
    } catch (e) {
      showToast(`${e}`, { variant: "error" });
    }
  }, []);

  const getThisDeviceIdentity = useCallback(async () => {
    try {
      const result: OwnIdentity = await invoke("get_this_device_identity");
      setOwnIdentity(result);
    } catch (e) {
      // With automatic start off, a stopped core is expected, not fatal.
      const app = await invoke<{ startCore: boolean }>(
        "get_app_settings",
      ).catch(() => null);
      if (app && !app.startCore) {
        showToast(
          "The core is not running. Start it from the tray menu (Restart core).",
        );
        return;
      }
      showToast(`${e}`, {
        variant: "error",
        onOk: () => appWindow.close(),
        okLabel: "Close App",
      });
    }
  }, []);

  // Tell the core whether the user can see the window, so its network
  // controller stays quiet while nobody is looking (minimised, hidden to the
  // tray, or another virtual desktop).
  useEffect(() => {
    const report = () => {
      void invoke("set_ui_visible", {
        visible: document.visibilityState === "visible",
      }).catch(() => {});
    };
    report();
    document.addEventListener("visibilitychange", report);
    return () => {
      document.removeEventListener("visibilitychange", report);
      void invoke("set_ui_visible", { visible: false }).catch(() => {});
    };
  }, []);

  useEffect(() => {
    // The main window stays hidden until these first requests settle, so it
    // opens already populated instead of flashing empty lists.
    const initialLoads = [
      getThisDeviceIdentity(),
      refreshPaired(),
      refreshAvailable(),
      refreshHistory(),
      refreshGuidance(),
    ];

    async function positionAppWindow() {
      // Positioning is best-effort. On Wayland/WSLg there may be no monitor
      // info or setPosition may be refused; that must never keep the window
      // from being shown, or the app is invisible on desktops without a tray.
      try {
        // Only on launch: sessionStorage survives a reload (Ctrl+R, Refresh)
        // but not a restart, so a refresh doesn't snap a moved window back.
        let placed = false;
        try {
          placed = sessionStorage.getItem("clipx-window-placed") === "1";
        } catch {
          // Storage unavailable: treat as a fresh launch and place the window.
        }
        const monitor = placed ? null : await currentMonitor();
        if (monitor) {
          const windowSize = await appWindow.outerSize();
          const workArea = monitor.workArea;
          const margin = 30;
          const x =
            workArea.position.x +
            workArea.size.width -
            windowSize.width -
            margin;
          const y =
            workArea.position.y +
            workArea.size.height -
            windowSize.height -
            margin;
          await appWindow.setPosition(new PhysicalPosition(x, y));
          sessionStorage.setItem("clipx-window-placed", "1");
        }
      } catch (error) {
        console.debug(
          "Clipx: could not position the window; using default placement.",
          error,
        );
      }
      // Hidden only for login launches on systems that have a tray to reopen
      // it from (decided by the core side); a manual launch always shows.
      const hidden = await invoke<boolean>("start_hidden").catch(() => false);
      if (!hidden) {
        // Wait for the first device/history data (capped, so a slow or failed
        // request can never keep the window from opening), then show it.
        await Promise.race([
          Promise.allSettled(initialLoads),
          new Promise<void>((resolve) => window.setTimeout(resolve, 2000)),
        ]);
        await appWindow.show();
      }
    }
    positionAppWindow();

    // Push-based sync: the core emits these whenever paired/connection or
    // clipboard-history state actually changes, so we just re-fetch on
    // demand instead of guessing an interval.
    let cancelled = false;
    const unlistenPromises = [
      listen("devices-changed", () => {
        if (cancelled) return;

        void refreshPaired();
        void refreshAvailable();
      }),
      listen("clipboard-changed", () => {
        if (!cancelled) refreshHistory();
      }),
      listen("network-guidance-changed", () => {
        if (!cancelled) void refreshGuidance();
      }),
      listen<{
        entry_id: string;
        file_id: string;
        done: number;
        total: number;
        state: string;
        message: string;
        file_name: string;
        direction: string;
        device_name: string;
      }>("file-transfer", ({ payload }) => {
        if (cancelled) return;
        if (payload.direction === "download" && payload.state === "failed") {
          const reason =
            payload.message === "Device is not connected"
              ? `${payload.device_name} is not connected`
              : payload.message;
          showToast(`Can't download ${payload.file_name}: ${reason}`, {
            variant: "error",
          });
        }
        setDownloadProgress((prev) => ({
          ...prev,
          [payload.entry_id]: payload,
          [payload.file_id]: payload,
        }));
      }),
      listen("open-diagnostics", () => {
        if (!cancelled) setScreen("diagnostics");
      }),
      // Registered once, for the lifetime of the app — routes by
      // device_id to whichever "Requesting…" button it belongs to.
      listen<PairingEventPayload>("pairing-event", ({ payload }) => {
        if (cancelled) return;
        if (payload.state === PAIRING_STATE.STARTED) return;

        setAvailable((prev) =>
          prev.map((d) =>
            d.fingerprint === payload.device_id ? { ...d, pairing: "idle" } : d,
          ),
        );

        if (payload.state === PAIRING_STATE.FAILED) {
          showToast(payload.message || "Pairing failed", { variant: "error" });
        }
      }),
    ];
    return () => {
      cancelled = true;
      unlistenPromises.forEach((p) => p.then((unlisten) => unlisten()));
    };
  }, []);

  async function handleConnect(fingerprint: string) {
    setPaired((prev) =>
      prev.map((d) =>
        d.fingerprint === fingerprint ? { ...d, connection: "connecting" } : d,
      ),
    );
    try {
      await invoke("connect_device", { deviceId: fingerprint });
    } catch (e) {
      showToast(`${e}`, { variant: "error" });
    }
    // Do not refresh here: connect_device resolving only means the request
    // was made, not that the connection is up. The devices-changed event
    // will pick up the real state, which gives "connecting" time to show.
  }

  async function handleDisconnect(fingerprint: string) {
    setDetailFingerprint(null);
    try {
      await invoke("disconnect_device", { deviceId: fingerprint });
    } catch (e) {
      showToast(`${e}`, { variant: "error" });
    } finally {
      refreshPaired();
    }
  }

  async function handleForget(fingerprint: string) {
    setDetailFingerprint(null);
    setPaired((prev) => prev.filter((d) => d.fingerprint !== fingerprint)); // optimistic
    try {
      await invoke("forget_device", { deviceId: fingerprint });
    } catch (e) {
      showToast(`${e}`, { variant: "error" });
      refreshPaired(); // roll back the optimistic removal on failure
    }
  }

  async function handleToggleAutoConnect(fingerprint: string, value: boolean) {
    setPaired((prev) =>
      prev.map((d) =>
        d.fingerprint === fingerprint ? { ...d, autoConnect: value } : d,
      ),
    );
    try {
      await invoke("set_auto_connect", {
        deviceId: fingerprint,
        autoConnect: value,
      });
    } catch (e) {
      showToast(`${e}`, { variant: "error" });
      refreshPaired();
    }
  }

  async function updateSendPrefs(
    fingerprint: string,
    patch: { autoSend?: boolean; sendKinds?: number },
  ) {
    setPaired((prev) =>
      prev.map((d) => (d.fingerprint === fingerprint ? { ...d, ...patch } : d)),
    );
    try {
      const applied = await invoke<{ autoSend: boolean; sendKinds: number }>(
        "set_send_prefs",
        {
          deviceId: fingerprint,
          autoSend: patch.autoSend ?? null,
          sendKinds: patch.sendKinds ?? null,
        },
      );
      // show what the core actually applied
      setPaired((prev) =>
        prev.map((d) =>
          d.fingerprint === fingerprint
            ? { ...d, autoSend: applied.autoSend, sendKinds: applied.sendKinds }
            : d,
        ),
      );
    } catch (e) {
      showToast(`${e}`, { variant: "error" });
      refreshPaired();
    }
  }

  function handleToggleAutoSend(fingerprint: string, value: boolean) {
    return updateSendPrefs(fingerprint, { autoSend: value });
  }

  function handleChangeSendKinds(fingerprint: string, mask: number) {
    return updateSendPrefs(fingerprint, { sendKinds: mask });
  }

  async function handlePair(fingerprint: string) {
    setAvailable((prev) =>
      prev.map((d) =>
        d.fingerprint === fingerprint ? { ...d, pairing: "requesting" } : d,
      ),
    );
    try {
      await invoke("pair_device", { deviceId: fingerprint });
    } catch (e) {
      showToast(`${e}`, { variant: "error" });
      setAvailable((prev) =>
        prev.map((d) =>
          d.fingerprint === fingerprint ? { ...d, pairing: "idle" } : d,
        ),
      );
      return;
    }

    // Normal resolution comes from the "pairing-event" listener registered
    // once in the top-level useEffect. Core's own pair session TTL is 90s —
    // this is just a last-resort safety net in case an event is ever missed.
    setTimeout(() => {
      setAvailable((prev) =>
        prev.map((d) =>
          d.fingerprint === fingerprint && d.pairing === "requesting"
            ? { ...d, pairing: "idle" }
            : d,
        ),
      );
    }, 95_000);
  }

  // Copy goes through the core (not the webview clipboard) so the write is
  // registered with the echo guard and rich text keeps its HTML.
  function handleCopy(id: string) {
    invoke("copy_clipboard_entry", { id })
      .then(() => showToast("Copied to clipboard"))
      .catch((e) => showToast(`${e}`, { variant: "error" }));
  }

  async function handleOpenLink(id: string) {
    try {
      await invoke<string>("open_clipboard_link", { id });
    } catch (e) {
      showToast(`${e}`, { variant: "error" });
    }
  }

  async function handleSaveHistoryImage(id: string) {
    try {
      await invoke<string>("save_clipboard_image", { id });
      showToast("Image saved to Downloads");
    } catch (e) {
      showToast(`${e}`, { variant: "error" });
    }
  }

  const UNDO_WINDOW_MS = 7000;

  function handleRemoveHistory(id: string) {
    setHistory((prev) => prev.filter((item) => item.id !== id));
    pendingRemovals.current.add(id);
    const timer = setTimeout(() => {
      invoke("remove_clipboard_entry", { id })
        .catch((e) => showToast(`${e}`, { variant: "error" }))
        .finally(() => pendingRemovals.current.delete(id));
    }, UNDO_WINDOW_MS);
    showToast("Removing clip item from history", {
      variant: "info",
      cancelLabel: "Undo",
      duration: UNDO_WINDOW_MS,
      onCancel: () => {
        clearTimeout(timer);
        pendingRemovals.current.delete(id);
        refreshHistory();
      },
    });
  }

  function handleClearAll() {
    const ids = history.map((item) => item.id);
    ids.forEach((id) => pendingRemovals.current.add(id));
    setHistory([]);
    const timer = setTimeout(() => {
      invoke("clear_clipboard_history")
        .catch((e) => showToast(`${e}`, { variant: "error" }))
        .finally(() => ids.forEach((id) => pendingRemovals.current.delete(id)));
    }, UNDO_WINDOW_MS);
    showToast("Clear all clipboard history", {
      variant: "info",
      cancelLabel: "Undo",
      duration: UNDO_WINDOW_MS,
      onCancel: () => {
        clearTimeout(timer);
        ids.forEach((id) => pendingRemovals.current.delete(id));
        refreshHistory();
      },
    });
  }

  function openTextEditor() {
    const existingText =
      sendContent?.source === "written"
        ? sendContent.text
        : sendContent?.source === "clipboard" &&
            sendContent.clipboard.kind !== "image"
          ? sendContent.clipboard.text
          : "";

    setTextDraft(existingText);
    setEditingText(true);
  }

  function saveWrittenText() {
    if (!textDraft.trim()) {
      showToast("Enter some text before saving");
      return;
    }

    setSendContent({
      source: "written",
      text: textDraft,
    });

    setEditingText(false);
  }

  const connectedDevices = paired.filter((d) => d.connection === "connected");
  const connectedCount = connectedDevices.length;
  // Picked devices that are still connected. Empty = send to all connected.
  const activeTargets = sendTargets.filter((fp) =>
    connectedDevices.some((d) => d.fingerprint === fp),
  );
  // Devices were picked, but none of them is connected any more.
  const targetsUnavailable =
    sendTargets.length > 0 && activeTargets.length === 0;
  const targetNames = connectedDevices
    .filter((d) => activeTargets.includes(d.fingerprint))
    .map((d) => d.name)
    .join(", ");

  function toggleSendTarget(fp: string) {
    setSendTargets((prev) =>
      prev.includes(fp) ? prev.filter((x) => x !== fp) : [...prev, fp],
    );
  }

  async function sendDroppedToDevice(fp: string, paths: string[]) {
    const device = pairedRef.current.find((d) => d.fingerprint === fp);
    if (!device) return;
    if (device.connection !== "connected") {
      showToast(`${device.name} is not connected`, { variant: "error" });
      return;
    }
    try {
      const files = await invoke<PickedFile[]>("get_dropped_files", { paths });
      if (!files.length) {
        showToast("Only files can be dropped on a device", {
          variant: "error",
        });
        return;
      }
      for (const file of files) {
        await invoke("send_file_path", {
          name: file.name,
          mimeType: file.mimeType,
          path: file.path,
          targets: [fp],
        });
      }
      showToast(`${files.length} file(s) offered to ${device.name}`);
    } catch (e) {
      showToast(`${e}`, { variant: "error" });
    }
  }

  const refreshCurrentClipboard = useCallback(async () => {
    const clipboard = navigator.clipboard;

    if (!clipboard) {
      showToast("Clipboard access is unavailable", {
        variant: "error",
      });
      return;
    }

    // First try the richer clipboard API.
    if (typeof clipboard.read === "function") {
      try {
        const items = await clipboard.read();
        const item = items[0];

        if (item) {
          // Rich text
          if (item.types.includes("text/html")) {
            const html = await (await item.getType("text/html")).text();

            const text = item.types.includes("text/plain")
              ? await (await item.getType("text/plain")).text()
              : html.replace(/<[^>]*>/g, "");

            setSendContent({
              source: "clipboard",
              clipboard: {
                kind: "rich_text",
                text,
                html,
              },
            });

            return;
          }

          // Image
          const imageType = item.types.find((type) =>
            type.startsWith("image/"),
          );

          if (imageType) {
            const blob = await item.getType(imageType);
            const bitmap = await createImageBitmap(blob);

            try {
              const canvas = document.createElement("canvas");
              canvas.width = bitmap.width;
              canvas.height = bitmap.height;

              const ctx = canvas.getContext("2d");

              if (ctx) {
                ctx.drawImage(bitmap, 0, 0);

                const pixels = ctx.getImageData(
                  0,
                  0,
                  bitmap.width,
                  bitmap.height,
                ).data;

                setSendContent({
                  source: "clipboard",
                  clipboard: {
                    kind: "image",
                    text: `Image ${bitmap.width}×${bitmap.height}`,
                    width: bitmap.width,
                    height: bitmap.height,
                    rgba: Array.from(pixels),
                  },
                });

                return;
              }
            } finally {
              bitmap.close();
            }
          }
        }
      } catch (error) {
        // Rich clipboard access failed.
        // Continue and try the simpler text API below.
        console.debug(
          "Clipx: rich clipboard read failed; trying readText().",
          error,
        );
      }
    }

    // Fallback: plain text clipboard access.
    try {
      const text = await clipboard.readText();

      if (!text) {
        showToast("The system clipboard is empty");
        return;
      }

      setSendContent({
        source: "clipboard",
        clipboard: {
          kind: "text",
          text,
        },
      });
    } catch (error) {
      showToast(`Could not read clipboard: ${String(error)}`, {
        variant: "error",
      });
    }
  }, []);

  async function addPickedFiles(files: PickedFile[]) {
    const pool = [...outgoingRef.current];
    const accepted: PickedFile[] = [];
    let skipped = 0;
    for (const file of files) {
      let dup = pool.some((e) => e.path === file.path);
      if (!dup) {
        // Cheap filter first: only compare bytes against same-size files.
        for (const e of pool.filter((e) => e.size === file.size)) {
          const same = await invoke<boolean>("files_identical", {
            a: e.path,
            b: file.path,
          }).catch(() => false);
          if (same) {
            dup = true;
            break;
          }
        }
      }
      if (dup) skipped++;
      else {
        pool.push(file);
        accepted.push(file);
      }
    }
    if (accepted.length) {
      setOutgoingFiles((prev) => [
        ...prev,
        ...accepted.filter((f) => !prev.some((p) => p.path === f.path)),
      ]);
    }
    if (skipped)
      showToast(`${skipped} duplicate file${skipped === 1 ? "" : "s"} skipped`);
  }

  async function pickFiles() {
    try {
      const files = await invoke<PickedFile[]>("pick_files");
      addPickedFiles(files);
    } catch (e) {
      showToast(`${e}`, { variant: "error" });
    }
  }

  const sendReadyItems = useCallback(async () => {
    if (connectedCount === 0) {
      showToast("No connected devices", { variant: "error" });
      return;
    }

    if (targetsUnavailable) {
      showToast("The selected device is not connected", { variant: "error" });
      return;
    }
    const targets = activeTargets;

    const hasContent = !!sendContent;

    if (!hasContent && outgoingFiles.length === 0) {
      showToast("Nothing ready to send", { variant: "error" });
      return;
    }

    setSendingReadyItems(true);

    try {
      if (sendContent) {
        if (sendContent.source === "written") {
          await invoke(sendAsLink ? "send_link" : "send_text", {
            content: sendContent.text,
            targets,
          });
        } else {
          const item = sendContent.clipboard;

          if (sendAsLink && item.kind !== "image") {
            await invoke("send_link", { content: item.text, targets });
          } else if (item.kind === "rich_text") {
            await invoke("send_rich_text", {
              text: item.text,
              html: item.html || item.text,
              targets,
            });
          } else if (
            item.kind === "image" &&
            item.rgba &&
            item.width &&
            item.height
          ) {
            await invoke("send_image", {
              width: item.width,
              height: item.height,
              rgba: item.rgba,
              targets,
            });
          } else {
            await invoke("send_text", {
              content: item.text,
              targets,
            });
          }
        }
      }

      for (const file of outgoingFiles) {
        await invoke("send_file_path", {
          name: file.name,
          mimeType: file.mimeType,
          path: file.path,
          targets,
        });
      }

      setOutgoingFiles([]);

      showToast(
        `${(hasContent ? 1 : 0) + outgoingFiles.length} item(s) offered`,
      );
    } catch (e) {
      showToast(`${e}`, { variant: "error" });
    } finally {
      setSendingReadyItems(false);
    }
  }, [
    connectedCount,
    sendContent,
    sendAsLink,
    outgoingFiles,
    activeTargets,
    targetsUnavailable,
  ]);

  async function handleDownloadHistoryFile(id: string) {
    // Shown first: a failure event can arrive before the command returns.
    showToast("File download requested");
    try {
      await invoke("download_clipboard_file", { id });
    } catch (e) {
      showToast(`${e}`, { variant: "error" });
    }
  }

  async function handleRevealHistoryFile(path: string) {
    try {
      await invoke("reveal_file_location", { path });
    } catch (e) {
      showToast(`${e}`, { variant: "error" });
    }
  }

  const detailDevice =
    paired.find((d) => d.fingerprint === detailFingerprint) ?? null;

  const liveLogs = useLiveLogs(screen === "diagnostics");
  const [helpTopic, setHelpTopic] = useState<HelpTopicId | null>(null);
  useEffect(() => {
    if (screen !== "diagnostics") setHelpTopic(null);
  }, [screen]);
  const firewall = useFirewallGuidance(
    screen === "diagnostics" || !!guidance?.quietNetwork,
  );
  const [logLevel, setLogLevel] = useState<LogLevel>(
    () => (localStorage.getItem("logLevel") as LogLevel | null) ?? "DEBUG",
  );
  const appLogs = useAppLogs();
  const [logsFullScreen, setLogsFullScreen] = useState(false);
  const [logSource, setLogSource] = useState<LogSource>(
    () => (localStorage.getItem("logSource") as LogSource | null) ?? "core",
  );
  useEffect(() => {
    localStorage.setItem("logLevel", logLevel);
    localStorage.setItem("logSource", logSource);
  }, [logLevel, logSource]);
  // The live feed, or the saved file's tail when the core can't be reached.
  const shownRows = () => {
    const app = logSource === "core" ? [] : appLogs;
    if (liveLogs.live) {
      const core = logSource === "app" ? [] : liveLogs.entries;
      return liveRows(
        [...core, ...app].sort((a, b) => a.timeMs - b.timeMs),
        logLevel,
      );
    }
    const saved =
      logSource === "app"
        ? []
        : fileRows(visibleDiagnosticLogs(diagnostics, diagnosticsClearMarker));
    return [...saved, ...liveRows(app, logLevel)];
  };

  const refreshDiagnostics = useCallback(async () => {
    try {
      setDiagnostics(
        await invoke<DiagnosticSnapshot>("get_diagnostic_snapshot"),
      );
      setDiagnosticsError(null);
    } catch (error) {
      setDiagnosticsError(String(error));
    }
  }, []);

  useEffect(() => {
    if (screen !== "diagnostics") return;
    void refreshDiagnostics();
    const timer = window.setInterval(() => {
      void refreshDiagnostics();
    }, 2000);
    return () => window.clearInterval(timer);
  }, [screen, refreshDiagnostics]);

  async function handleOpenLogsFolder() {
    try {
      const path = await invoke<string>("open_logs_folder");
      showToast(`Opened logs folder: ${path}`);
    } catch (error) {
      showToast(String(error), { variant: "error" });
    }
  }

  async function handleCopyDiagnosticReport(rows = shownRows()) {
    const reportLogs = rows.map(rowToLine);
    const report = [
      "Clipx diagnostic report",
      `Application version: ${diagnostics?.appVersion ?? "unknown"}`,
      `Platform: ${navigator.userAgent}`,
      `Core status: ${diagnostics?.coreStatus ?? "unknown"}`,
      `Log directory: ${diagnostics?.logDirectory ?? "unknown"}`,
      `Latest log file: ${diagnostics?.latestLogFile ?? "none"}`,
      "",
      ...reportLogs,
    ].join("\n");
    try {
      if (!navigator.clipboard)
        throw new Error("Clipboard access is unavailable");
      await navigator.clipboard.writeText(report);
      showToast("Diagnostic report copied. Review it before sharing.");
    } catch (error) {
      showToast(String(error), { variant: "error" });
    }
  }

  async function handleClearDiagnosticView() {
    if (liveLogs.live) {
      try {
        clearAppLogs();
        await liveLogs.clear();
        showToast("Cleared the live logs. Saved log files were not changed.");
      } catch (error) {
        showToast(String(error), { variant: "error" });
      }
      return;
    }
    const logs = diagnostics?.recentLogs ?? [];
    setDiagnosticsClearMarker(logs.length ? logs[logs.length - 1] : null);
    showToast(
      "Cleared the visible log view. Saved log files were not changed.",
    );
  }

  function renderDevicesScreen() {
    return (
      <ScrollFade className="devices-panel-scroll">
        <div className="devices-grid">
          <section className="device-section">
            <div className="section-header">
              <h2 className="section-title">Paired Devices</h2>
            </div>
            <CollapsibleList
              items={paired}
              keyOf={(d) => d.fingerprint}
              renderItem={(d) => (
                <PairedRow
                  device={d}
                  onConnect={handleConnect}
                  onOpenDetail={handleOpenDetail}
                  dropActive={dropTargetFp === d.fingerprint}
                />
              )}
              emptyTitle="No paired devices"
              emptyHint="Pair a nearby device to sync your clipboard."
            />
          </section>

          <section className="device-section">
            <div className="section-header">
              <h2 className="section-title">Nearby Devices</h2>
            </div>
            {/* The list and the guidance cards scroll together, so a card that
                grows (the share card with its code) is never cut off. */}
            <ScrollFade className="nearby-scroll">
              <div className="nearby-body">
                {available.length === 0 ? (
                  <EmptyState
                    title="No nearby devices yet"
                    hint={"Discovered devices will appear here automatically."}
                  />
                ) : (
                  <div className="device-list">
                    {available.map((d) => (
                      <AvailableRow
                        key={d.fingerprint}
                        device={d}
                        onPair={handlePair}
                      />
                    ))}
                  </div>
                )}
                {guidance?.quietNetwork &&
                  firewall &&
                  firewall.platform === "linux" && (
                    <button
                      className="word-button"
                      onClick={() => {
                        setScreen("diagnostics");
                        setHelpTopic("firewall");
                      }}
                    >
                      Can’t be found? Check the firewall
                    </button>
                  )}
                {/* Below the list, never instead of it: sharing a network is
                    useful even when devices are already listed. */}
                {guidance && (
                  <NetworkGuidanceCards
                    guidance={guidance}
                    onAction={handleNetworkAction}
                  />
                )}
                {guidance && (
                  <P2pCard guidance={guidance} onAction={handleNetworkAction} />
                )}
              </div>
            </ScrollFade>
          </section>
        </div>
      </ScrollFade>
    );
  }

  function renderSyncScreen() {
    const readyCount = (sendContent ? 1 : 0) + outgoingFiles.length;

    const contentKindLabel = !sendContent
      ? null
      : sendAsLink
        ? "Link"
        : sendContent.source === "written"
          ? "Written text"
          : sendContent.clipboard.kind === "image"
            ? "Image"
            : sendContent.clipboard.kind === "rich_text"
              ? "Rich text"
              : "Text";

    return (
      <section
        className={`sync-screen ${isFileDragActive ? "sync-screen--dragging" : ""}`}
      >
        <ScrollFade className="sync-scroll">
          <div className="sync-shell">
            <header className="sync-page-header">
              <div>
                <div className="sync-heading-row">
                  <div className="sync-device-transfer-icon" aria-hidden="true">
                    <Send size={20} />
                  </div>
                  <div
                    style={{
                      flex: "1",
                      display: "flex",
                      justifyContent: "space-between",
                      alignItems: "center",
                    }}
                  >
                    <div className="sync-heading">Send</div>
                    <div
                      className={`sync-connection-pill ${connectedCount > 0 ? "online" : "offline"}`}
                    >
                      <span className="status-dot" />
                      {connectedCount > 0
                        ? `${connectedCount} connected`
                        : "No device connected"}
                    </div>
                  </div>
                </div>
              </div>
            </header>

            <div className="sync-layout">
              <div className="sync-primary-column">
                <section className="sync-panel clipboard-panel">
                  <div className="sync-panel-header sync-clipboard-header">
                    <div className="sync-panel-title">Content to send</div>

                    <div className="sync-clipboard-actions">
                      {contentKindLabel && (
                        <span className="sync-kind ready">
                          {contentKindLabel}
                        </span>
                      )}

                      <button
                        className={`sync-icon-action word-button${sendAsLink ? " active" : ""}`}
                        onClick={() => setSendAsLink((on) => !on)}
                        title={
                          canSendAsLink
                            ? "Send as a link (opens on the other device)"
                            : "Send as a link (needs a web address)"
                        }
                        aria-label="Send as link"
                        aria-pressed={sendAsLink}
                        disabled={
                          !canSendAsLink || editingText || sendingReadyItems
                        }
                      >
                        <Link2 size={16} />
                      </button>

                      <button
                        className="sync-icon-action word-button"
                        onClick={refreshCurrentClipboard}
                        title="Paste from system clipboard"
                        aria-label="Paste from system clipboard"
                        disabled={editingText || sendingReadyItems}
                      >
                        <ClipboardPaste size={16} />
                      </button>

                      <button
                        className="sync-icon-action word-button"
                        onClick={openTextEditor}
                        title="Write your own text"
                        aria-label="Write your own text"
                        disabled={editingText || sendingReadyItems}
                      >
                        <PencilLine size={16} />
                      </button>
                    </div>
                  </div>

                  {editingText ? (
                    <div className="sync-message-editor-wrap">
                      <ScrollFadeTextarea
                        className="sync-message-editor"
                        value={textDraft}
                        onChange={(e) => setTextDraft(e.target.value)}
                        placeholder="Write a message or paste text here..."
                        rows={5}
                        autoFocus
                        aria-label="Message to send"
                      />

                      <div className="sync-message-editor-footer">
                        <button
                          className="sync-editor-cancel"
                          onClick={() => setEditingText(false)}
                        >
                          Cancel
                        </button>

                        <button
                          className="sync-editor-save"
                          onClick={saveWrittenText}
                          disabled={!textDraft.trim()}
                        >
                          Save text
                        </button>
                      </div>
                    </div>
                  ) : sendContent ? (
                    <div className="sync-clipboard-preview">
                      <div className="sync-preview-icon">
                        {sendAsLink ? (
                          <Link2 size={16} />
                        ) : sendContent.source === "written" ? (
                          <Type size={16} />
                        ) : sendContent.clipboard.kind === "image" ? (
                          <ImageIcon size={16} />
                        ) : sendContent.clipboard.kind === "rich_text" ? (
                          <FileText size={16} />
                        ) : (
                          <Type size={16} />
                        )}
                      </div>

                      <div className="sync-preview-copy">
                        <div className="sync-preview-text">
                          {sendContent.source === "written"
                            ? sendContent.text
                            : sendContent.clipboard.text}
                        </div>

                        <div className="sync-preview-meta">
                          {sendAsLink
                            ? "Sent as a link · opens on the other device"
                            : sendContent.source === "written"
                              ? "Written text"
                              : "From system clipboard"}
                        </div>
                      </div>

                      <button
                        className="sync-selection-remove"
                        title="Remove content"
                        aria-label="Remove content from send queue"
                        onClick={() => setSendContent(null)}
                      >
                        <X size={14} />
                      </button>
                    </div>
                  ) : (
                    <button
                      type="button"
                      className="sync-clipboard-empty"
                      onClick={refreshCurrentClipboard}
                      title="Paste from system clipboard"
                    >
                      <div className="sync-empty-glyph">
                        <ClipboardPaste size={20} />
                      </div>

                      <div>
                        <div className="sync-empty-title">Nothing selected</div>

                        <div className="sync-empty-copy">
                          Paste something from your clipboard or write your own
                          message.
                        </div>
                      </div>
                    </button>
                  )}
                </section>

                <section className="sync-panel files-panel">
                  <div className="sync-panel-header">
                    <div>
                      <div className="sync-panel-title">Files to send</div>
                      <div className="sync-panel-subtitle">
                        Files stay local until you explicitly press Send.
                      </div>
                    </div>
                    {outgoingFiles.length > 0 && (
                      <div className="sync-file-extras">
                        <button
                          className="word-button"
                          onClick={() => {
                            setOutgoingFiles([]);
                          }}
                        >
                          Clear all
                        </button>
                        <span className="sync-count-chip">
                          {outgoingFiles.length}
                        </span>
                      </div>
                    )}
                  </div>

                  <button
                    className={`sync-dropzone ${isFileDragActive ? "dragging" : ""}`}
                    onClick={pickFiles}
                    title="Choose files"
                  >
                    <div className="sync-drop-icon">
                      <Upload size={22} />
                    </div>
                    <div className="sync-drop-title">Drop files anywhere</div>
                    <div className="sync-drop-copy">
                      or click to choose files
                    </div>
                  </button>

                  {outgoingFiles.length > 0 && (
                    <div className="sync-file-list">
                      {outgoingFiles.map((file, index) => (
                        <div
                          className="sync-file-row"
                          key={`${file.name}:${file.size}:${index}`}
                        >
                          <div className="sync-file-icon">
                            {file.mimeType.startsWith("image/") ? (
                              <ImageIcon size={16} />
                            ) : (
                              <FileIcon size={16} />
                            )}
                          </div>
                          <div className="sync-file-info">
                            <div className="sync-file-name">{file.name}</div>
                            <div className="sync-file-meta">
                              {file.mimeType} · {formatDataSize(file.size)}
                            </div>
                          </div>
                          <button
                            className="sync-file-remove"
                            title={`Remove ${file.name}`}
                            onClick={() =>
                              setOutgoingFiles((prev) =>
                                prev.filter((_, i) => i !== index),
                              )
                            }
                          >
                            <X size={14} />
                          </button>
                        </div>
                      ))}
                    </div>
                  )}
                </section>
              </div>

              <aside className="sync-aside">
                <div className="sync-summary-panel">
                  <div className="sync-summary-label">READY TO SEND</div>
                  <div className="sync-summary-number">{readyCount}</div>
                  <div className="sync-summary-caption">
                    {readyCount === 1 ? "item" : "items"} in this send
                  </div>

                  <div className="sync-summary-breakdown">
                    {sendContent && (
                      <div className="sync-breakdown-row">
                        <span>
                          {sendContent.source === "written"
                            ? "Written text"
                            : "Clipboard"}
                        </span>
                        <strong>1</strong>
                      </div>
                    )}
                    {outgoingFiles.length > 0 && (
                      <div className="sync-breakdown-row">
                        <span>Files</span>
                        <strong>{outgoingFiles.length}</strong>
                      </div>
                    )}
                    {!sendContent && outgoingFiles.length === 0 && (
                      <div className="sync-breakdown-empty">
                        Add something to the queue to enable sending.
                      </div>
                    )}
                  </div>

                  {connectedDevices.length > 0 && (
                    <div className="sync-recipients">
                      <div className="sync-recipients-title">Send to</div>
                      <div className="filter-chips">
                        <button
                          type="button"
                          className={`filter-chip${sendTargets.length === 0 ? " on" : ""}`}
                          aria-pressed={sendTargets.length === 0}
                          onClick={() => setSendTargets([])}
                        >
                          All connected
                        </button>
                        {connectedDevices.map((d) => {
                          const on = sendTargets.includes(d.fingerprint);
                          return (
                            <button
                              key={d.fingerprint}
                              type="button"
                              className={`filter-chip${on ? " on" : ""}`}
                              aria-pressed={on}
                              onClick={() => toggleSendTarget(d.fingerprint)}
                            >
                              {d.name}
                            </button>
                          );
                        })}
                      </div>
                    </div>
                  )}

                  <div className="sync-summary-destination">
                    <span
                      className={`status-dot ${connectedCount > 0 ? "connected" : "disconnected"}`}
                    />
                    <div>
                      <div>
                        {connectedCount === 0
                          ? "No connected devices"
                          : activeTargets.length > 0
                            ? "Selected devices"
                            : "Connected devices"}
                      </div>
                      <small>
                        {connectedCount === 0
                          ? "Connect a paired device first."
                          : targetsUnavailable
                            ? "The selected device is not connected."
                            : activeTargets.length > 0
                              ? `Only ${targetNames} will receive this.`
                              : "The bundle will be sent to connected peers."}
                      </small>
                    </div>
                  </div>

                  <div className="sync-send-action">
                    <button
                      className="sync-send-button"
                      onClick={sendReadyItems}
                      disabled={
                        sendingReadyItems ||
                        connectedCount === 0 ||
                        targetsUnavailable ||
                        readyCount === 0
                      }
                    >
                      <Send size={15} className="sync-send-arrow" />
                      <span>{sendingReadyItems ? "Preparing…" : "Send"}</span>
                    </button>
                  </div>

                  <div className="sync-summary-note">
                    Files are offered as downloadable content and remain
                    available for up to 24 hours.
                  </div>
                </div>
              </aside>
            </div>
          </div>
        </ScrollFade>
      </section>
    );
  }

  function renderDiagnosticsScreen() {
    if (helpTopic) {
      return <HelpPanel topic={helpTopic} onBack={() => setHelpTopic(null)} />;
    }
    // What is wrong, in the user's terms, and the Help topic that explains it.
    const problems: [string, HelpTopicId][] = [];
    if (guidance?.wifiRadio === "off") {
      problems.push(["Wi-Fi is off.", "no-network"]);
    }
    if (guidance?.noNetwork) {
      problems.push(["Not connected to a local network.", "no-network"]);
    }
    if (guidance?.quietNetwork) {
      problems.push(["No other Clipx device has been heard.", "discovery"]);
    }
    if (guidance?.lastError) problems.push([guidance.lastError, "discovery"]);
    if (firewall?.configured === false) {
      problems.push([
        "Other devices may be unable to reach Clipx through the firewall.",
        "firewall",
      ]);
    }
    // Windows needs no card once set up; Linux and macOS are set up by hand.
    const showFirewall =
      !!firewall &&
      firewall.platform !== "windows" &&
      (firewall.platform === "linux"
        ? firewall.manager !== null || !!guidance?.quietNetwork
        : !!guidance?.quietNetwork);
    const visibleLogs = shownRows();
    const logFilters = (
      <>
        <Select<LogSource>
          label="Log source"
          value={logSource}
          options={[
            { value: "core", label: "Core" },
            { value: "app", label: "App" },
            { value: "all", label: "All" },
          ]}
          onChange={setLogSource}
        />
        {liveLogs.live ? (
          <Select<LogLevel>
            label="Log level"
            value={logLevel}
            options={[
              { value: "ERROR", label: "Errors" },
              { value: "WARN", label: "Warnings" },
              { value: "INFO", label: "Info" },
              { value: "DEBUG", label: "Debug" },
            ]}
            onChange={setLogLevel}
          />
        ) : (
          <span>From the log file, core not reachable</span>
        )}
      </>
    );

    return (
      <section className="diagnostics-screen">
        <div className="diagnostics-heading">
          <div>
            <h2>Diagnostics</h2>
            <p>
              Watch what the core is doing. Clear empties this view; saved log
              files are kept.
            </p>
          </div>
          <div className="diagnostics-actions">
            <button
              className="word-button"
              onClick={() => setHelpTopic("discovery")}
            >
              Help
            </button>
            <button
              className="diagnostics-action-button"
              onClick={handleOpenLogsFolder}
              title="Open the folder containing saved log files"
              aria-label="Open logs folder"
            >
              <FolderOpen size={16} aria-hidden="true" />
            </button>
            <button
              className="diagnostics-action-button"
              onClick={() => handleCopyDiagnosticReport()}
              disabled={!diagnostics}
              title="Copy diagnostic report to clipboard"
              aria-label="Copy diagnostic report"
            >
              <Copy size={16} aria-hidden="true" />
            </button>
            <button
              className="diagnostics-action-button"
              onClick={() => setLogsFullScreen(true)}
              title="Show logs full screen"
              aria-label="Show logs full screen"
            >
              <Maximize2 size={16} aria-hidden="true" />
            </button>
            <button
              className="diagnostics-action-button"
              onClick={handleClearDiagnosticView}
              disabled={visibleLogs.length === 0}
              title="Clear visible log entries (saved log files are kept)"
              aria-label="Clear visible log entries without deleting saved log files"
            >
              <Trash2 size={16} aria-hidden="true" />
            </button>
          </div>
        </div>
        {problems.map(([text, topic]) => (
          <div className="diagnostics-card" key={text}>
            <strong>{text}</strong>
            <button className="word-button" onClick={() => setHelpTopic(topic)}>
              Learn more
            </button>
          </div>
        ))}
        {showFirewall && firewall && <FirewallCard guidance={firewall} />}
        <div className="diagnostics-summary">
          <div className="diagnostics-card">
            <span>Application version</span>
            <strong>{diagnostics?.appVersion ?? "Checking…"}</strong>
          </div>
          <div className="diagnostics-card">
            <span>Core status</span>
            <strong
              className={`diagnostics-status diagnostics-status--${diagnostics?.coreStatus ?? "unknown"}`}
            >
              {diagnostics?.coreStatus ?? "Checking…"}
            </strong>
          </div>
          <div className="diagnostics-card">
            <span>Log location</span>
            <strong className="diagnostics-path">
              {diagnostics?.logDirectory ?? "Loading…"}
            </strong>
          </div>
        </div>
        <section className="diagnostics-log-panel">
          <div className="diagnostics-log-heading">
            <h3>{liveLogs.live ? "Live logs" : "Saved logs"}</h3>
            {logFilters}
          </div>
          {diagnosticsError && (
            <p className="diagnostics-error">{diagnosticsError}</p>
          )}
          <ScrollFade
            className="diagnostics-log-scroll"
            autoScrollKey={visibleLogs.map(rowToLine).join("\n")}
          >
            <LogLines rows={visibleLogs} />
          </ScrollFade>
        </section>
        {logsFullScreen && (
          <FullScreenLogs
            rows={visibleLogs}
            filters={logFilters}
            onCopy={(rows) => handleCopyDiagnosticReport(rows)}
            onClear={handleClearDiagnosticView}
            onClose={() => setLogsFullScreen(false)}
          />
        )}
        <p className="diagnostics-privacy">
          Diagnostic logs can contain technical details such as local paths,
          device names, or network information. Review the report before sharing
          it.
        </p>
      </section>
    );
  }

  function renderHistoryScreen() {
    return (
      <section className="history-screen">
        <div className="history-content">
          <div className="history-header">
            <div className="history-title-group">
              <h2 className="history-title">Clipboard History</h2>
              {history.length > 0 && (
                <span className="history-count">{history.length}</span>
              )}
            </div>
            {history.length > 0 && (
              <button className="word-button critical" onClick={handleClearAll}>
                Clear all
              </button>
            )}
          </div>
          {history.length === 0 ? (
            <EmptyState
              title="Nothing here yet"
              hint="Items received from other devices will show up here."
            />
          ) : (
            <ScrollFade className="history-scroll">
              <div className="device-list">
                {history.map((item) => (
                  <ClipRow
                    key={item.id}
                    item={item}
                    onCopy={handleCopy}
                    onRemove={handleRemoveHistory}
                    onDownload={handleDownloadHistoryFile}
                    onSaveImage={handleSaveHistoryImage}
                    onOpenLink={handleOpenLink}
                    onReveal={handleRevealHistoryFile}
                    transfer={
                      downloadProgress[item.id] ??
                      (item.fileId ? downloadProgress[item.fileId] : undefined)
                    }
                    nowMs={nowMs}
                  />
                ))}
              </div>
            </ScrollFade>
          )}
        </div>
      </section>
    );
  }

  return (
    <>
      <header className="title-bar" data-tauri-drag-region>
        <div className="app-logo">
          <img src="/clipx-icon.png" alt="clipx logo" />
          <span className="titlebar-divider" />
          <div className="title-right-controls">
            <button
              className="icon-button titlebar-icon"
              title="settings"
              onClick={(e) => {
                const bar = e.currentTarget.closest<HTMLElement>(".title-bar");
                const top = bar?.offsetHeight ?? 36;
                document.documentElement.style.setProperty(
                  "--titlebar-h",
                  `${top}px`,
                );
                // The overlay starts below the title bar, so shift the origin.
                const anchor = anchorOf(e.currentTarget);
                setSettingsAnchor(anchor && { ...anchor, y: anchor.y - top });
                void getThisDeviceIdentity();
                setShowSettings(true);
              }}
            >
              <Settings size={15} />
            </button>
            <button
              className={`icon-button titlebar-icon${notifBadge.unread > 0 ? " has-badge" : ""}`}
              title={
                notifBadge.unread > 0
                  ? `Notifications (${notifBadge.unread} unread)`
                  : "Notifications"
              }
              onClick={() => {
                invoke("open_notification_center").catch((error) =>
                  showToast(String(error), { variant: "error" }),
                );
              }}
            >
              <Bell size={15} />
              {notifBadge.unread > 0 && (
                <span
                  className={`titlebar-badge${notifBadge.waiting > 0 ? " urgent" : ""}`}
                >
                  {notifBadge.unread > 9 ? "9+" : notifBadge.unread}
                </span>
              )}
            </button>
          </div>
        </div>
        <div className="window-controls">
          <button
            className="icon-button titlebar-icon"
            title={
              screen === "devices" ? "Clipboard history" : "Back to devices"
            }
            onClick={() =>
              setScreen(screen === "devices" ? "history" : "devices")
            }
          >
            {screen === "devices" ? (
              <History size={15} />
            ) : (
              <ArrowLeft size={15} />
            )}
          </button>

          <button
            className="icon-button titlebar-icon"
            title="Send"
            onClick={() => setScreen("sync")}
          >
            <Send size={15} />
          </button>

          <span className="titlebar-divider" />

          <button
            className="icon-button titlebar-icon"
            title="Help & diagnostics"
            onClick={() => setScreen("diagnostics")}
          >
            <CircleHelp size={15} />
          </button>

          <button
            className={`icon-button titlebar-icon ${showIdentityDisabled ? "button-disable" : ""}`}
            title="Device identity"
            onClick={(e) => {
              const anchor = anchorOf(e.currentTarget);
              getThisDeviceIdentity().finally(() => {
                if (showIdentityDisabled) return;
                setIdentityAnchor(anchor);
                setShowIdentity(true);
              });
            }}
          >
            <MonitorSmartphone size={15} />
          </button>

          <button className="closing-button" onClick={() => appWindow.close()}>
            <X size={16} />
          </button>
        </div>
      </header>

      <main>
        {screen === "devices"
          ? renderDevicesScreen()
          : screen === "sync"
            ? renderSyncScreen()
            : screen === "history"
              ? renderHistoryScreen()
              : renderDiagnosticsScreen()}
      </main>

      {showSettings && (
        <SettingsWindow
          anchor={settingsAnchor}
          port={ownIdentity.wsPort}
          historyCount={history.length}
          onClearHistory={handleClearAll}
          onNetworkAction={handleNetworkAction}
          onClose={() => setShowSettings(false)}
        />
      )}

      {showIdentity && (
        <DeviceIdentity
          identity={ownIdentity}
          anchor={identityAnchor}
          onClose={() => setShowIdentity(false)}
        />
      )}

      {detailDevice && (
        <DeviceDetail
          device={detailDevice}
          anchor={detailAnchor}
          onClose={() => setDetailFingerprint(null)}
          onDisconnect={handleDisconnect}
          onForget={handleForget}
          onToggleAutoConnect={handleToggleAutoConnect}
          onToggleAutoSend={handleToggleAutoSend}
          onChangeSendKinds={handleChangeSendKinds}
        />
      )}

      <Toast toasts={toasts} />
    </>
  );
}

export default App;

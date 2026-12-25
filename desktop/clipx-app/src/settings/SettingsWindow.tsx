import { emit, listen } from "@tauri-apps/api/event";
import type {
  NetworkActionName,
  NetworkGuidance,
  PairedDevice,
} from "../types";
import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  ArrowRightLeft,
  Bell,
  Clipboard as ClipboardIcon,
  HardDrive,
  Network,
  Palette,
  Settings,
  ShieldCheck,
  X,
} from "lucide-react";
import { Popover } from "../components/Popover";
import type { Anchor } from "../components/Popover";
import { showToast } from "../components/toast";
import { Chevron, Row, Select, Toggle } from "./controls";
import {
  ACCENTS,
  applyAccent,
  applyTheme,
  loadPrefs,
  savePrefs,
} from "./prefs";
import { JoinNetworkForm } from "../components/NetworkGuidanceCards";
import type { ThemeChoice } from "./prefs";

const CATEGORIES = [
  { name: "General", Icon: Settings },
  { name: "Appearance", Icon: Palette },
  { name: "Notifications", Icon: Bell },
  { name: "Clipboard", Icon: ClipboardIcon },
  { name: "Transfers", Icon: ArrowRightLeft },
  { name: "Network", Icon: Network },
  { name: "Privacy & Security", Icon: ShieldCheck },
  { name: "Storage & Data", Icon: HardDrive },
] as const;
type AppSettings = {
  startMinimized: boolean;
  closeToTray: boolean;
  startCore: boolean;
  useNotificationCenter: boolean;
};

type Category = (typeof CATEGORIES)[number]["name"];

const fail = (e: unknown) => showToast(`${e}`, { variant: "error" });

// Placeholders for settings that aren't built yet.
function Off({ label, on = false }: { label: string; on?: boolean }) {
  return <Toggle label={label} on={on} disabled />;
}

function Fixed({ label, value }: { label: string; value: string }) {
  return (
    <Select
      label={label}
      value={value}
      options={[{ value, label: value }]}
      disabled
    />
  );
}

function Action({ text, critical }: { text: string; critical?: boolean }) {
  return (
    <button
      type="button"
      className={`word-button${critical ? " critical" : ""}`}
      disabled
    >
      {text}
    </button>
  );
}

export function SettingsWindow({
  anchor,
  port,
  historyCount,
  onClearHistory,
  onNetworkAction,
  onClose,
}: {
  anchor: Anchor | null;
  port: number;
  historyCount: number;
  onClearHistory: () => void;
  onNetworkAction: (
    action: NetworkActionName,
    credentials?: { ssid: string; passphrase: string },
  ) => Promise<void>;
  onClose: () => void;
}) {
  const [category, setCategory] = useState<Category>("General");
  const [prefs, setPrefs] = useState(loadPrefs);

  // Null until the core has said what this device supports.
  const [net, setNet] = useState<NetworkGuidance | null>(null);
  useEffect(() => {
    const read = () =>
      invoke<NetworkGuidance>("get_network_guidance")
        .then(setNet)
        .catch((e) => console.debug("Clipx: network status", e));
    void read();
    const unlisten = listen("network-guidance-changed", () => void read());
    return () => void unlisten.then((stop) => stop());
  }, []);
  const canP2p = net?.canWifiDirectP2p ?? null;
  const busy = !net || net.busy !== "";

  const run = (action: NetworkActionName) =>
    invoke("network_action", {
      action,
      fiveGhz:
        action === "start_hotspot" &&
        !!net?.canChooseHotspotBand &&
        loadPrefs().hotspot5ghz,
    }).catch(fail);

  const [joining, setJoining] = useState(false);
  const closeJoin = useCallback(() => setJoining(false), []);
  useEffect(() => {
    if (!joining) return;
    // Escape closes this dialog, not the settings window under it.
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      closeJoin();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [joining, closeJoin]);

  // A second press confirms; there is no undo.
  const [confirmForget, setConfirmForget] = useState(false);
  const forgetAll = async () => {
    if (!confirmForget) {
      setConfirmForget(true);
      return;
    }
    setConfirmForget(false);
    try {
      const devices = await invoke<PairedDevice[]>("get_paired_devices");
      for (const d of devices) {
        await invoke("forget_device", { deviceId: d.fingerprint });
      }
      showToast("All paired devices were forgotten");
    } catch (e) {
      fail(e);
    }
  };

  const setP2p = (enabled: boolean) => {
    setPrefs(savePrefs({ wifiDirectP2p: enabled }));
    void emit("p2p-pref-changed", enabled);
    // Off also leaves the connections, not just the search.
    if (!enabled) {
      invoke("network_action", { action: "disconnect_p2p" }).catch((e) =>
        console.error("Clipx: could not turn Wi-Fi Direct off", e),
      );
    }
  };
  const [autostart, setAutostart] = useState<boolean | null>(null);

  // Null until read: the toggles stay off limits rather than guess.
  const [app, setApp] = useState<AppSettings | null>(null);
  useEffect(() => {
    invoke<AppSettings>("get_app_settings").then(setApp).catch(fail);
  }, []);
  const saveApp = (patch: Partial<AppSettings>) => {
    if (!app) return;
    invoke<AppSettings>("set_app_settings", {
      settings: { ...app, ...patch },
    })
      .then(setApp)
      .catch(fail);
  };

  useEffect(() => {
    // Hides the screen underneath so the window's own background shows through.
    document.documentElement.classList.add("settings-open");
    invoke<boolean>("get_autostart").then(setAutostart).catch(fail);
    return () => document.documentElement.classList.remove("settings-open");
  }, []);

  const section = (name: Category) =>
    `setting-section${category === name ? " active" : ""}`;

  const accentName =
    ACCENTS.find((a) => a.value === prefs.accent)?.name ?? "Custom";

  return (
    <Popover
      anchor={anchor}
      variant="grow"
      className="settings-window"
      onClose={onClose}
    >
      {(close) => (
        <div className="settings-frame" role="dialog" aria-label="Settings">
          <header className="settings-header">
            <h2>Settings</h2>
            <button
              type="button"
              className="icon-button titlebar-icon"
              aria-label="Close settings"
              onClick={close}
            >
              <X size={16} />
            </button>
          </header>

          <div className="settings-body">
            <nav className="settings-nav">
              {CATEGORIES.map(({ name, Icon }) => (
                <button
                  key={name}
                  type="button"
                  aria-current={category === name}
                  onClick={() => setCategory(name)}
                  style={{
                    display: "flex",
                    alignItems: "center",
                    gap: 8,
                    whiteSpace: "nowrap",
                  }}
                >
                  <Icon size={15} style={{ flexShrink: 0 }} />
                  {name}
                </button>
              ))}
            </nav>

            <div className="settings-content">
              <section className={section("General")}>
                <h3>General</h3>
                <Row title="Launch at startup">
                  <Toggle
                    label="Launch Clipx at startup"
                    on={!!autostart}
                    disabled={autostart === null}
                    onChange={(enabled) =>
                      invoke<boolean>("set_autostart", { enabled })
                        .then(setAutostart)
                        .catch(fail)
                    }
                  />
                </Row>
                <Row title="Start minimized to tray">
                  <Toggle
                    label="Start minimized to tray"
                    on={!!app?.startMinimized}
                    disabled={!app}
                    onChange={(startMinimized) => saveApp({ startMinimized })}
                  />
                </Row>
                <Row
                  title="Close to system tray"
                  hint="Off: closing the window quits Clipx."
                >
                  <Toggle
                    label="Close to system tray"
                    on={app?.closeToTray ?? true}
                    disabled={!app}
                    onChange={(closeToTray) => saveApp({ closeToTray })}
                  />
                </Row>
                <Row
                  title="Start the core when Clipx opens"
                  hint="Off: start it from the tray menu with Restart core."
                >
                  <Toggle
                    label="Start the core automatically"
                    on={app?.startCore ?? true}
                    disabled={!app}
                    onChange={(startCore) => saveApp({ startCore })}
                  />
                </Row>
              </section>

              <section className={section("Appearance")}>
                <h3>Appearance</h3>
                <Row title="Theme">
                  <Select<ThemeChoice>
                    label="Theme"
                    value={prefs.theme}
                    options={[
                      { value: "system", label: "System" },
                      { value: "light", label: "Light" },
                      { value: "dark", label: "Dark" },
                    ]}
                    onChange={(theme) => {
                      setPrefs(savePrefs({ theme }));
                      applyTheme(theme).catch(fail);
                    }}
                  />
                </Row>
                <Row
                  title="Accent color"
                  hint="Buttons, switches and highlights"
                >
                  <Chevron label="Accent color" value={accentName}>
                    {(done) => {
                      const pick = (accent: string) => {
                        setPrefs(savePrefs({ accent }));
                        applyAccent(accent).catch(fail);
                        done();
                      };
                      return (
                        <>
                          <div className="swatches">
                            {ACCENTS.map((a) => (
                              <button
                                key={a.value}
                                type="button"
                                className="swatch"
                                style={{ background: a.value }}
                                title={a.name}
                                aria-label={a.name}
                                aria-pressed={a.value === prefs.accent}
                                onClick={() => pick(a.value)}
                              />
                            ))}
                          </div>
                          <button
                            type="button"
                            className="overflow-menu-item"
                            onClick={() => pick(ACCENTS[0].value)}
                          >
                            Reset to blue
                          </button>
                        </>
                      );
                    }}
                  </Chevron>
                </Row>
              </section>

              <section className={section("Notifications")}>
                <h3>Notifications</h3>
                <Row
                  title="Use app notification center"
                  hint="System notifications offer fewer features and may be unreliable on some operating systems, such as Linux."
                >
                  <Toggle
                    label="Use app notification center"
                    on={app?.useNotificationCenter ?? true}
                    disabled={!app}
                    onChange={(enabled) =>
                      invoke<AppSettings>("set_use_notification_center", {
                        enabled,
                      })
                        .then(setApp)
                        .catch(fail)
                    }
                  />
                </Row>
                <Row title="Keep on top while something needs attention">
                  <Toggle
                    label="Keep notifications on top"
                    on={prefs.keepNotificationsOnTop}
                    onChange={(enabled) => {
                      setPrefs(savePrefs({ keepNotificationsOnTop: enabled }));
                      invoke("nc_set_keep_on_top", { enabled }).catch(fail);
                    }}
                  />
                </Row>
                <Row title="Play notification sounds">
                  <Toggle
                    label="Play notification sounds"
                    on={prefs.notificationSounds}
                    onChange={(notificationSounds) =>
                      setPrefs(savePrefs({ notificationSounds }))
                    }
                  />
                </Row>
              </section>

              <section className={section("Clipboard")}>
                <h3>Clipboard</h3>
                <Row
                  title="Automatic clipboard sharing"
                  hint="Pause or resume sharing for all devices"
                  soon
                >
                  <Off label="Automatic clipboard sharing" on />
                </Row>
                <Row title="Send images as file offers" soon>
                  <Off label="Send images as file offers" />
                </Row>
                <Row
                  title="Inline image size limit"
                  hint="Larger images are sent as file offers"
                  soon
                >
                  <Fixed label="Inline image size limit" value="10 MiB" />
                </Row>
                <Row title="History limit" soon>
                  <Fixed label="History limit" value="200 items" />
                </Row>
                <Row title="Detect links in copied text" soon>
                  <Off label="Detect links" />
                </Row>
              </section>

              <section className={section("Transfers")}>
                <h3>Transfers</h3>
                <Row
                  title="Download location"
                  hint="Received files are saved in Downloads/Clipx"
                >
                  <button
                    type="button"
                    className="word-button"
                    onClick={() => invoke("open_downloads_folder").catch(fail)}
                  >
                    Open
                  </button>
                </Row>
                <Row title="Keep file offers for" soon>
                  <Fixed label="Keep file offers for" value="24 hours" />
                </Row>
                <Row
                  title="Simultaneous transfers"
                  hint="The rest wait in a queue."
                  soon
                >
                  <Fixed label="Simultaneous transfers" value="5" />
                </Row>
                <Row
                  title="Upload window"
                  hint="1 MiB chunks in flight. 1 means send and wait."
                  soon
                >
                  <Fixed label="Upload window" value="8" />
                </Row>
              </section>

              <section className={section("Network")}>
                <h3>Network</h3>
                <Row title="Network links" hint="Status of detected links">
                  <Chevron
                    label="Network links"
                    value={net ? `${net.links.length} ready` : "…"}
                    disabled={!net}
                  >
                    {() =>
                      net?.links.length ? (
                        net.links.map((l) => (
                          <div key={l.name} className="overflow-menu-item">
                            {l.name} ({l.kind.replace("_", " ")})
                          </div>
                        ))
                      ) : (
                        <div className="overflow-menu-item">
                          No usable network
                        </div>
                      )
                    }
                  </Chevron>
                </Row>
                <Row
                  title="Port"
                  hint="A new port must be allowed through your firewall."
                  soon
                >
                  <Chevron label="Port" value={port || 8080} disabled />
                </Row>
                <Row
                  title="Wi-Fi"
                  hint={net?.wifiRadio === "on" ? "Wi-Fi is on." : undefined}
                >
                  <button
                    type="button"
                    className="word-button"
                    disabled={busy || !net?.canEnableWifi}
                    onClick={() => run("enable_wifi")}
                  >
                    Turn on
                  </button>
                </Row>
                <Row
                  title="Hotspot"
                  hint="Join details appear in Nearby Devices."
                >
                  <button
                    type="button"
                    className="word-button"
                    disabled={busy || (!net?.groupExists && !net?.canStartHotspot)}
                    onClick={() =>
                      run(net?.groupExists ? "stop_group" : "start_hotspot")
                    }
                  >
                    {net?.groupExists ? "Stop" : "Start"}
                  </button>
                </Row>
                <Row title="Wi-Fi Direct group">
                  <button
                    type="button"
                    className="word-button"
                    disabled={busy || net?.groupExists || !net?.canStartGroup}
                    onClick={() => run("start_group")}
                  >
                    Create
                  </button>
                </Row>
                <Row title="Another network" hint="Type its name or scan its code">
                  <button
                    type="button"
                    className="word-button"
                    disabled={!net?.canJoinNetwork}
                    onClick={() => setJoining(true)}
                  >
                    Join
                  </button>
                </Row>

                <Row
                  title="Wi-Fi Direct P2P"
                  hint={
                    canP2p === false
                      ? "Wi-Fi Direct P2P is not supported on this device."
                      : "Finds and connects nearby devices directly. No joining credentials."
                  }
                >
                  <Toggle
                    label="Wi-Fi Direct P2P"
                    on={canP2p === true && prefs.wifiDirectP2p}
                    disabled={canP2p !== true}
                    onChange={setP2p}
                  />
                </Row>
              </section>

              <section className={section("Privacy & Security")}>
                <h3>Privacy & Security</h3>
                <Row
                  title="Reset device identity"
                  hint="All devices will need to pair again."
                  soon
                >
                  <Action text="Reset" critical />
                </Row>
                <Row
                  title="Forget all paired devices"
                  hint="Removes every trusted device"
                >
                  <button
                    type="button"
                    className="word-button critical"
                    onClick={forgetAll}
                    onBlur={() => setConfirmForget(false)}
                  >
                    {confirmForget ? "Confirm" : "Forget all"}
                  </button>
                </Row>
              </section>

              <section className={section("Storage & Data")}>
                <h3>Storage & Data</h3>
                <Row title="Storage usage" soon>
                  <Chevron label="Storage usage" value="View" disabled />
                </Row>
                <Row
                  title="Temporary transfer data"
                  hint="Pending offers and unfinished transfers"
                  soon
                >
                  <Action text="Clear" critical />
                </Row>
                <Row title="Clipboard history">
                  <button
                    type="button"
                    className="word-button critical"
                    disabled={historyCount === 0}
                    onClick={onClearHistory}
                  >
                    Clear all
                  </button>
                </Row>
              </section>
            </div>
          </div>

          {joining && net && (
            <div className="settings-dialog-overlay" onClick={closeJoin}>
              <div
                className="settings-dialog"
                role="dialog"
                aria-label="Join another network"
                onClick={(e) => e.stopPropagation()}
              >
                <header className="settings-header">
                  <h2>Join another network</h2>
                  <button
                    type="button"
                    className="icon-button titlebar-icon"
                    aria-label="Close"
                    onClick={closeJoin}
                  >
                    <X size={16} />
                  </button>
                </header>
                <div className="settings-dialog-body">
                  <JoinNetworkForm
                    guidance={net}
                    onAction={onNetworkAction}
                    onJoined={closeJoin}
                  />
                  {net.lastError && (
                    <p className="guidance-error">{net.lastError}</p>
                  )}
                </div>
              </div>
            </div>
          )}
        </div>
      )}
    </Popover>
  );
}

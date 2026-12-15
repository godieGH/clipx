import { useEffect, useState } from "react";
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
  onClose,
}: {
  anchor: Anchor | null;
  port: number;
  historyCount: number;
  onClearHistory: () => void;
  onClose: () => void;
}) {
  const [category, setCategory] = useState<Category>("General");
  const [prefs, setPrefs] = useState(loadPrefs);
  const [autostart, setAutostart] = useState<boolean | null>(null);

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
                <Row title="Start minimized to tray" soon>
                  <Off label="Start minimized to tray" />
                </Row>
                <Row title="Close to system tray" soon>
                  <Off label="Close to system tray" on />
                </Row>
                <Row
                  title="Start the core when Clipx opens"
                  hint="Sharing only works while the core is running."
                  soon
                >
                  <Off label="Start the core automatically" on />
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
                  soon
                >
                  <Off label="Use app notification center" on />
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
                <Row title="Play notification sounds" soon>
                  <Off label="Play notification sounds" on />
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
                <Row title="Download location" soon>
                  <Chevron
                    label="Download location"
                    value="Downloads/Clipx"
                    disabled
                  />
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
                <Row title="Network links" hint="Status of detected links" soon>
                  <Chevron label="Network links" value="View" disabled />
                </Row>
                <Row
                  title="Port"
                  hint="A new port must be allowed through your firewall."
                  soon
                >
                  <Chevron label="Port" value={port || 8080} disabled />
                </Row>
                <Row title="Wi-Fi" soon>
                  <Action text="Turn on" />
                </Row>
                <Row title="Hotspot" soon>
                  <Action text="Start" />
                </Row>
                <Row title="Wi-Fi Direct group" soon>
                  <Action text="Create" />
                </Row>
                <Row title="Another network" soon>
                  <Action text="Join" />
                </Row>

                {/**
                 * This feature enables devices of supported hardware, 
                 * to start and manages a real no credential WI-FI direct p2p network.
                 * On desktop this feature has to be enabled, since it is unreliable across
                 * Oses. On android it is enabled by default, starts discovery when user clicks 
                 * the scan button on the main screen(opens the nearby device screen) 
                 * and turns off when the leave the nearby device screen and no device has been
                 * discovered.
                 * 
                 * On desktop when enabled, it starts only when app main window is visible
                 * And off when not and no device has been discovered.
                 * Note the feature doesn't care if there is already a network it just a channel
                 * for clipx to find and try to connect other clipx device as simple and as fast
                 * as possible.
                 * On MacOs and Linux this feature might be unreliable, compared to android and windows.
                 * Which have been tested to work even across windows <—> android, but doesn't say
                 * It might work on all windows and android devices.
                 */}
                <Row
                  title="Enable p2p (only on supported devices)"
                  soon
                  hint="Starts a WI-FI direct p2p device discovery. No joining credentials."
                >
                  <Off label="enable p2p discovery" />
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
                  soon
                >
                  <Action text="Forget all" critical />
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
        </div>
      )}
    </Popover>
  );
}

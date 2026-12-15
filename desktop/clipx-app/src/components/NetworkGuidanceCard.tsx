import { useState, type ReactNode } from "react";
import { QRCodeSVG } from "qrcode.react";
import { ChevronDown, ChevronRight, Info, Wifi, WifiOff } from "lucide-react";
import type { NetworkActionName, NetworkGuidance } from "../types";
import { QrScanner } from "./QrScanner";
import { wifiQrPayload } from "./wifiQr";
import { ScrollFade } from "./ScrollFade";

type Props = {
  guidance: NetworkGuidance;
  /** Asks the core to do something. Resolves when the core accepted it. */
  onAction: (
    action: NetworkActionName,
    credentials?: { ssid: string; passphrase: string },
  ) => Promise<void>;
};

const KIND_LABEL: Record<string, string> = {
  wifi: "Wi-Fi",
  ethernet: "Ethernet",
  wifi_direct: "Wi-Fi Direct",
};

const BUSY_LABEL: Record<string, string> = {
  enable_wifi: "Waiting for Wi-Fi…",
  start_group: "Creating the network…",
  stop_group: "Stopping the network…",
  join: "Joining the network…",
};

/** A small animated ring that says "something is happening". */
function Spinner() {
  return <span className="guidance-spinner" aria-hidden="true" />;
}

/** The main message of the card, styled as an information label. */
function InfoLabel({
  children,
  working = false,
}: {
  children: ReactNode;
  /** Shows a spinner instead of the icon: the core is busy in the background. */
  working?: boolean;
}) {
  return (
    <div className="guidance-info" role="status">
      {working ? <Spinner /> : <Info size={14} aria-hidden="true" />}
      <div>{children}</div>
    </div>
  );
}

/**
 * Names the networks Clipx can use, without naming a medium it cannot tell:
 * "your Wi-Fi (Home) network", or just "your network" when the platform could
 * not classify the link.
 */
function LinkNames({ links }: { links: NetworkGuidance["links"] }) {
  const names = links
    .map((l) =>
      KIND_LABEL[l.kind] ? `${KIND_LABEL[l.kind]} (${l.name})` : l.name,
    )
    .filter((n, i, all) => all.indexOf(n) === i);

  if (names.length === 0) return <>your network</>;

  return (
    <>
      your {names.length === 1 ? "network" : "networks"}:
      <ul>
        {names.map((name) => (
          <li key={name}>{name}</li>
        ))}
      </ul>
      but has not heard another Clipx device on{" "}
      {names.length === 1 ? "this network" : "these networks"}.
    </>
  );
}

/**
 * Replaces the "Nearby devices" list while there is something the user should
 * know: no network, a network nobody is on, or a network Clipx is hosting.
 *
 * It only says what the core observed ("has not heard a device"), never that
 * no device exists, and it only offers what this platform can do.
 */
export function NetworkGuidanceCard({ guidance, onAction }: Props) {
  const [tab, setTab] = useState<"create" | "join">("create");
  const [ssid, setSsid] = useState("");
  const [passphrase, setPassphrase] = useState("");
  const [scanning, setScanning] = useState(false);
  const [scanned, setScanned] = useState(false);
  const busy = guidance.busy !== "";
  const canCreate = guidance.canHostGroup;
  const canJoin = guidance.canJoinNetwork;
  // Fall back to the other tab when the chosen one is not available here.
  const activeTab =
    tab === "join"
      ? canJoin
        ? "join"
        : "create"
      : canCreate
        ? "create"
        : "join";

  const run = (
    action: NetworkActionName,
    credentials?: { ssid: string; passphrase: string },
  ) => {
    // Refusals are shown through the toast by the caller.
    void onAction(action, credentials);
  };

  /** A button label that shows a spinner while its action is running. */
  const label = (action: NetworkGuidance["busy"], idle: string) =>
    guidance.busy === action ? (
      <>
        <Spinner /> {BUSY_LABEL[action]}
      </>
    ) : (
      idle
    );

  if (guidance.state === "hosting") {
    return (
      <div
        className="guidance-card"
        role="region"
        aria-label="Network guidance"
      >
        <div className="guidance-head">
          <Wifi size={16} />
          <span className="guidance-title">Join this network</span>
        </div>
        <InfoLabel>
          Scan this code with your other device, or join the network by hand.
        </InfoLabel>
        <div className="guidance-qr">
          <QRCodeSVG
            value={wifiQrPayload(
              guidance.hostedSsid,
              guidance.hostedPassphrase,
            )}
            size={148}
            level="H"
            marginSize={4}
            bgColor="#ffffff"
            fgColor="#000000"
            imageSettings={{
              src: "/clip-icon.svg",
              width: 26,
              height: 26,
              excavate: true,
            }}
          />
        </div>
        <dl className="guidance-credentials">
          <dt>Network</dt>
          <dd>{guidance.hostedSsid}</dd>
          <dt>Password</dt>
          <dd>{guidance.hostedPassphrase}</dd>
        </dl>
        {guidance.lastError && (
          <p className="guidance-error">{guidance.lastError}</p>
        )}
        <div className="guidance-actions">
          <button
            className="device-action"
            disabled={busy}
            onClick={() => run("hide_group")}
          >
            Hide
          </button>
          <button
            className="device-action"
            disabled={busy}
            onClick={() => run("stop_group")}
          >
            {label("stop_group", "Stop sharing")}
          </button>
        </div>
      </div>
    );
  }

  const noNetwork = guidance.state === "noNetwork";
  const canTurnOnWifi =
    noNetwork &&
    guidance.canEnableWifi &&
    !guidance.waitingForNetwork &&
    !guidance.wifiOnNoNetwork;

  return (
      <div className="guidance-card" role="region" aria-label="Network guidance">
        <div className="guidance-head">
          {noNetwork ? <WifiOff size={16} /> : <Wifi size={16} />}
          <span className="guidance-title">
            {noNetwork ? "No network found" : "No devices heard yet"}
          </span>
        </div>

        {noNetwork ? (
          guidance.waitingForNetwork ? (
            <>
              <InfoLabel working>
                Wi-Fi is on. Waiting for it to connect to a network…
              </InfoLabel>
              <p className="guidance-hint">
                This usually takes a few seconds. If nothing connects, you can
                share a network from here instead.
              </p>
            </>
          ) : guidance.wifiOnNoNetwork ? (
            <>
              <InfoLabel>
                Wi-Fi is on, but it did not connect to a network.
              </InfoLabel>
              <p className="guidance-hint">
                Connect to one in your system's Wi-Fi settings. If these are not
                your networks, share one from here instead.
              </p>
            </>
          ) : (
            <>
              <InfoLabel>
                Clipx needs a network to find your other devices.
              </InfoLabel>
              <p className="guidance-hint">
                Turn on Wi-Fi and connect to one, or share a network from here.
              </p>
            </>
          )
        ) : (
          <>
            <InfoLabel>
              Clipx is currently using <LinkNames links={guidance.links} />
            </InfoLabel>
            <p className="guidance-hint">
              Check that your other device is on the same network and that Clipx
              is running. You can also connect the two directly.
            </p>
          </>
        )}

        {canTurnOnWifi && (
          <div className="guidance-actions">
            <button
              className="device-action"
              disabled={busy}
              onClick={() => run("enable_wifi")}
            >
              {label("enable_wifi", "Turn on Wi-Fi")}
            </button>
          </div>
        )}

        {(canCreate || canJoin) && (
          <>
            <div className="guidance-tabs" role="tablist">
              {canCreate && (
                <button
                  role="tab"
                  aria-selected={activeTab === "create"}
                  className={
                    activeTab === "create"
                      ? "guidance-tab active"
                      : "guidance-tab"
                  }
                  onClick={() => setTab("create")}
                >
                  Share a network
                </button>
              )}
              {canJoin && (
                <button
                  role="tab"
                  aria-selected={activeTab === "join"}
                  className={
                    activeTab === "join" ? "guidance-tab active" : "guidance-tab"
                  }
                  onClick={() => setTab("join")}
                >
                  Join a network
                </button>
              )}
            </div>

            {activeTab === "create" && canCreate && (
              <div className="guidance-panel">
                <p className="guidance-hint">
                  {guidance.groupExists
                    ? "Clipx is already sharing a network. Show its code to connect another device."
                    : "Clipx creates a network and shows a code. Scan it with your other device to connect the two directly."}
                </p>
                <div className="guidance-actions">
                  {guidance.groupExists ? (
                    <button
                      className="device-action"
                      disabled={busy}
                      onClick={() => run("show_group")}
                    >
                      Show credentials
                    </button>
                  ) : (
                    <button
                      className="device-action"
                      disabled={busy}
                      onClick={() => run("start_group")}
                    >
                      {label("start_group", "Create network")}
                    </button>
                  )}
                </div>
              </div>
            )}

            {activeTab === "join" && canJoin && (
              <form
                className="guidance-panel"
                onSubmit={(e) => {
                  e.preventDefault();
                  run("join", { ssid: ssid.trim(), passphrase });
                }}
              >
                <p className="guidance-hint">
                  Enter the name and password of the network your other device
                  shares, or scan its code.
                </p>
                <input
                  className="guidance-input"
                  placeholder="Network name"
                  value={ssid}
                  autoComplete="off"
                  spellCheck={false}
                  onChange={(e) => {
                    setSsid(e.target.value);
                    setScanned(false);
                  }}
                />
                <input
                  className="guidance-input"
                  placeholder="Password"
                  type="password"
                  value={passphrase}
                  autoComplete="off"
                  onChange={(e) => {
                    setPassphrase(e.target.value);
                    setScanned(false);
                  }}
                />
                {scanned && (
                  <p className="guidance-hint">
                    Filled in from the code. Check it, then press Join.
                  </p>
                )}
                <div className="guidance-actions">
                  <button
                    className="device-action"
                    type="submit"
                    disabled={busy || ssid.trim() === ""}
                  >
                    {label("join", "Join")}
                  </button>
                </div>

                <button
                  type="button"
                  className="guidance-toggle"
                  aria-expanded={scanning}
                  onClick={() => setScanning((open) => !open)}
                >
                  {scanning ? (
                    <ChevronDown size={14} />
                  ) : (
                    <ChevronRight size={14} />
                  )}
                  Scan a QR code instead
                </button>
                {scanning && (
                  <QrScanner
                    onScan={(credentials) => {
                      setSsid(credentials.ssid);
                      setPassphrase(credentials.passphrase);
                      setScanned(true);
                      setScanning(false);
                    }}
                  />
                )}
              </form>
            )}
          </>
        )}

        {guidance.lastError && (
          <p className="guidance-error">{guidance.lastError}</p>
        )}
      </div>
  );
}

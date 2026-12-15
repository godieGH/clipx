import { useState } from "react";
import { QRCodeSVG } from "qrcode.react";
import { Wifi, WifiOff } from "lucide-react";
import type { NetworkActionName, NetworkGuidance } from "../types";
import { wifiQrPayload } from "./wifiQr";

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

/** Names the networks Clipx can use, without naming a medium it cannot tell. */
function describeLinks(links: NetworkGuidance["links"]): string {
  const names = links
    .map((l) =>
      KIND_LABEL[l.kind] ? `${KIND_LABEL[l.kind]} (${l.name})` : l.name,
    )
    .filter((n, i, all) => all.indexOf(n) === i);
  if (names.length === 0) return "your network";
  if (names.length === 1) return names[0];
  return `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;
}

/**
 * Replaces the "Nearby devices" list while there is something the user should
 * know: no network, a network nobody is on, or a network Clipx is hosting.
 *
 * It only says what the core observed ("no announcement was heard"), never
 * that no device exists, and it only offers what this platform can do.
 */
export function NetworkGuidanceCard({ guidance, onAction }: Props) {
  const [tab, setTab] = useState<"create" | "join">("create");
  const [ssid, setSsid] = useState("");
  const [passphrase, setPassphrase] = useState("");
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
        <p className="guidance-text">
          Scan this code with your other device, or join the network by hand.
          This closes once Clipx hears a device.
        </p>
        <div className="guidance-qr">
          <QRCodeSVG
            value={wifiQrPayload(guidance.hostedSsid, guidance.hostedPassphrase)}
            size={148}
            level="M"
            marginSize={2}
            bgColor="#ffffff"
            fgColor="#000000"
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
            onClick={() => run("stop_group")}
          >
            {busy ? BUSY_LABEL[guidance.busy] : "Stop sharing"}
          </button>
        </div>
      </div>
    );
  }

  const noNetwork = guidance.state === "noNetwork";

  return (
    <div className="guidance-card" role="region" aria-label="Network guidance">
      <div className="guidance-head">
        {noNetwork ? <WifiOff size={16} /> : <Wifi size={16} />}
        <span className="guidance-title">
          {noNetwork ? "No network found" : "No devices heard yet"}
        </span>
      </div>

      {noNetwork ? (
        <p className="guidance-text">
          {guidance.wifiOnNoNetwork
            ? "Wi-Fi is on, but it did not connect to a network. Connect to one in your system's Wi-Fi settings. If these are not your networks, share one from here instead."
            : "Clipx needs a network to find your other devices. Turn on Wi-Fi and connect to one, or share a network from here."}
        </p>
      ) : (
        <p className="guidance-text">
          Clipx can use your <i>{describeLinks(guidance.links)}</i> networks,
          but has not heard another Clipx device on it. Check that your other
          device is on the same network and that Clipx is running. You can also
          connect the two directly.
        </p>
      )}

      {noNetwork && guidance.canEnableWifi && !guidance.wifiOnNoNetwork && (
        <div className="guidance-actions">
          <button
            className="device-action"
            disabled={busy}
            onClick={() => run("enable_wifi")}
          >
            {guidance.busy === "enable_wifi"
              ? BUSY_LABEL.enable_wifi
              : "Turn on Wi-Fi"}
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
              <p className="guidance-text">
                Clipx creates a network and shows a code. Scan it with your
                other device to connect the two directly.
              </p>
              <div className="guidance-actions">
                <button
                  className="device-action"
                  disabled={busy}
                  onClick={() => run("start_group")}
                >
                  {guidance.busy === "start_group"
                    ? BUSY_LABEL.start_group
                    : "Create network"}
                </button>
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
              <p className="guidance-text">
                Enter the name and password of the network your other device
                shares.
              </p>
              <input
                className="guidance-input"
                placeholder="Network name"
                value={ssid}
                autoComplete="off"
                spellCheck={false}
                onChange={(e) => setSsid(e.target.value)}
              />
              <input
                className="guidance-input"
                placeholder="Password"
                type="password"
                value={passphrase}
                autoComplete="off"
                onChange={(e) => setPassphrase(e.target.value)}
              />
              <div className="guidance-actions">
                <button
                  className="device-action"
                  type="submit"
                  disabled={busy || ssid.trim() === ""}
                >
                  {guidance.busy === "join" ? BUSY_LABEL.join : "Join"}
                </button>
              </div>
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

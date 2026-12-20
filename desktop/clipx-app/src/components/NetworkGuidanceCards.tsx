import { useEffect, useRef, useState, type ReactNode } from "react";
import { QRCodeSVG } from "qrcode.react";
import { ChevronDown, ChevronRight, CircleCheck, Info } from "lucide-react";
import type { NetworkActionName, NetworkGuidance } from "../types";
import { QrScanner } from "./QrScanner";
import { Toggle } from "../settings/controls";
import { loadPrefs, savePrefs } from "../settings/prefs";
import { wifiQrPayload } from "./wifiQr";

type Credentials = { ssid: string; passphrase: string };

/** Extra choices for an action. `fiveGhz` only matters for `start_hotspot`. */
export type ActionOptions = { fiveGhz?: boolean };

type Props = {
  guidance: NetworkGuidance;
  /** Asks the core to do something. Resolves when the core accepted it. */
  onAction: (
    action: NetworkActionName,
    credentials?: Credentials,
    options?: ActionOptions,
  ) => Promise<void>;
};

const KIND_LABEL: Record<string, string> = {
  wifi: "Wi-Fi",
  ethernet: "Ethernet",
  wifi_direct: "Wi-Fi Direct",
};

function Spinner() {
  return <span className="guidance-spinner" aria-hidden="true" />;
}

/** A message styled as an information label. */
function InfoLabel({ children }: { children: ReactNode }) {
  return (
    <div className="guidance-info" role="status">
      <Info size={14} aria-hidden="true" />
      <div>{children}</div>
    </div>
  );
}

/** "your Wi-Fi (Home) network", or "your network" when a medium is unknown. */
function LinkNames({ links }: { links: NetworkGuidance["links"] }) {
  const names = links
    .map((l) =>
      KIND_LABEL[l.kind] ? `${KIND_LABEL[l.kind]} (${l.name})` : l.name,
    )
    .filter((n, i, all) => all.indexOf(n) === i);
  if (names.length === 0) return <>your network</>;
  return (
    <>
      your <i>{names.join(", ")}</i>{" "}
      {names.length === 1 ? "network" : "networks"}
    </>
  );
}

/** One card: a title and hint on the left, a status or action on the right. */
function Row({
  title,
  hint,
  trailing,
  onClick,
}: {
  title: string;
  hint: ReactNode;
  trailing: ReactNode;
  onClick?: () => void;
}) {
  const body = (
    <>
      <div className="guidance-row-text">
        <div className="guidance-title">{title}</div>
        <div className="guidance-hint">{hint}</div>
      </div>
      <div className="guidance-trailing">{trailing}</div>
    </>
  );
  return onClick ? (
    <button
      type="button"
      className="guidance-row guidance-row-button"
      onClick={onClick}
    >
      {body}
    </button>
  ) : (
    <div className="guidance-row">{body}</div>
  );
}

/**
 * The network guidance cards. They are drawn from facts the core reports and
 * from this component's own memory of what the user already dealt with. They
 * sit below the list of nearby devices and never replace it.
 *
 * - Wi-Fi card: only if Wi-Fi was off. A button, then progress, then a check
 *   that says how it went. Hidden once the user opens sharing.
 * - Share card: always. Create a network, or show the one that exists, or join
 *   one (typed, or scanned with the camera, which joins by itself).
 */
export function NetworkGuidanceCards({ guidance, onAction }: Props) {
  // Wi-Fi was off at some point while this was on screen. A card for
  // something that was fine from the start would only be noise.
  const [wifiArmed, setWifiArmed] = useState(false);
  const [shareOpen, setShareOpen] = useState(false);
  const panelRef = useRef<HTMLDivElement | null>(null);

  // Opening the card, or the code appearing in it, may put the bottom of the
  // card below the visible area: bring it into view.
  useEffect(() => {
    if (!shareOpen) return;
    panelRef.current?.scrollIntoView({ block: "nearest", behavior: "smooth" });
  }, [shareOpen, guidance.groupExists]);
  const [joinOpen, setJoinOpen] = useState(false);
  const [scanning, setScanning] = useState(false);
  const [ssid, setSsid] = useState("");
  const [passphrase, setPassphrase] = useState("");
  const [pendingJoin, setPendingJoin] = useState<Credentials | null>(null);
  // Remembered between runs. It only takes effect while the core says the
  // band can be chosen, so a stale "on" never asks for what is not offered.
  const [wantFiveGhz, setWantFiveGhz] = useState(() => loadPrefs().hotspot5ghz);

  useEffect(() => {
    if (guidance.wifiRadio === "off") setWifiArmed(true);
  }, [guidance.wifiRadio]);

  const wasJoining = useRef(false);
  useEffect(() => {
    const joining = guidance.busy === "join";
    if (wasJoining.current && !joining && !guidance.lastError) {
      setSsid("");
      setPassphrase("");
      setPendingJoin(null);
      setJoinOpen(false);
    }
    wasJoining.current = joining;
  }, [guidance.busy, guidance.lastError]);

  const busy = guidance.busy !== "";
  const run = (
    action: NetworkActionName,
    credentials?: Credentials,
    options?: ActionOptions,
  ) => {
    // Refusals are shown through the toast by the caller.
    void onAction(action, credentials, options);
  };

  // The 5 GHz choice belongs to the Hotspot button, so it appears only when
  // that button does and the PC can use the band for the current connection.
  const bandChoice = guidance.canStartHotspot && guidance.canChooseHotspotBand;
  const fiveGhz = bandChoice && wantFiveGhz;

  /** Joins, after asking if that would cut the current connection. */
  const requestJoin = (credentials: Credentials) => {
    if (credentials.ssid.trim() === "") return;
    if (guidance.joinMayDisconnect) {
      setPendingJoin(credentials);
    } else {
      run("join", credentials);
    }
  };

  // ---- Wi-Fi card ----
  const flow = guidance.wifiFlow;
  const wifiWorking =
    guidance.busy === "enable_wifi" ||
    flow === "enabling" ||
    flow === "waiting";
  const wifiDone = guidance.wifiRadio === "on" && !wifiWorking;
  const showWifi =
    wifiArmed &&
    guidance.canEnableWifi &&
    !(shareOpen && wifiDone) &&
    guidance.wifiRadio !== "unavailable";

  let wifiHint: ReactNode = "Clipx needs Wi-Fi to find your other devices.";
  if (guidance.busy === "enable_wifi" || flow === "enabling") {
    wifiHint = "Turning Wi-Fi on…";
  } else if (flow === "waiting") {
    wifiHint = "Wi-Fi is on. Looking for a network…";
  } else if (flow === "connected") {
    wifiHint = "Wi-Fi is on and connected to a network.";
  } else if (flow === "notConnected") {
    wifiHint =
      "Wi-Fi is on, but no network connected. Connect to one in your system's Wi-Fi settings.";
  } else if (guidance.wifiRadio === "on") {
    wifiHint = "Wi-Fi is on.";
  }

  // ---- Share card ----
  const canShare = guidance.canStartGroup || guidance.canStartHotspot;
  const onlyOneKind = guidance.canStartGroup !== guidance.canStartHotspot;
  const shareHint = guidance.groupExists
    ? "Clipx is sharing a network. Show its code to connect another device."
    : "Create a network another device can join, even while you stay connected to your router.";

  return (
    <div className="guidance-stack" role="region" aria-label="Network guidance">
      {showWifi && (
        <Row
          title="Turn Wi-Fi on"
          hint={wifiHint}
          onClick={
            guidance.wifiRadio === "off" && !wifiWorking && !busy
              ? () => run("enable_wifi")
              : undefined
          }
          trailing={
            wifiWorking ? (
              <Spinner />
            ) : wifiDone ? (
              <CircleCheck size={18} className="guidance-done" />
            ) : (
              <ChevronRight size={18} />
            )
          }
        />
      )}

      {guidance.quietNetwork && (
        <InfoLabel>
          Clipx can use <LinkNames links={guidance.links} />, but has not heard
          another Clipx device on it. Check that your other device is on the
          same network and that Clipx is running.
        </InfoLabel>
      )}

      {guidance.noNetwork &&
        guidance.wifiRadio !== "off" &&
        guidance.wifiFlow !== "waiting" && (
          <InfoLabel>
            No network found. Connect to one in your system's Wi-Fi settings, or
            share a network below.
          </InfoLabel>
        )}

      <div className="guidance-card">
        <Row
          title="Share a network"
          hint={shareHint}
          onClick={() => setShareOpen((open) => !open)}
          trailing={
            shareOpen ? <ChevronDown size={18} /> : <ChevronRight size={18} />
          }
        />

        {shareOpen && (
          <div className="guidance-panel" ref={panelRef}>
            {guidance.groupExists ? (
              <>
                <p className="guidance-hint">
                  On the other device, scan this code. If it asks you to
                  confirm, tap Connect.
                </p>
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
                <div className="guidance-actions">
                  <button
                    className="device-action"
                    disabled={busy}
                    onClick={() => run("stop_group")}
                  >
                    {guidance.busy === "stop_group" ? (
                      <>
                        <Spinner /> Stopping…
                      </>
                    ) : (
                      "Stop sharing"
                    )}
                  </button>
                  <button
                    className="device-action"
                    onClick={() => setShareOpen(false)}
                  >
                    Hide
                  </button>
                </div>
              </>
            ) : canShare ? (
              <>
                {bandChoice && (
                  <Row
                    title="Require 5 GHz for Hotspot"
                    hint="Faster. The other device needs 5 GHz Wi-Fi too. Only the Hotspot button uses it."
                    trailing={
                      <Toggle
                        label="Use 5 GHz for Hotspot"
                        on={wantFiveGhz}
                        disabled={busy}
                        onChange={(on) => {
                          setWantFiveGhz(on);
                          savePrefs({ hotspot5ghz: on });
                        }}
                      />
                    }
                  />
                )}
              <div className="guidance-actions">
                {guidance.canStartGroup && (
                  <button
                    className="device-action"
                    disabled={busy}
                    title="A new network just for Clipx. Your current connection stays as it is."
                    onClick={() => run("start_group")}
                  >
                    {guidance.busy === "start_group" ? (
                      <>
                        <Spinner /> Creating…
                      </>
                    ) : onlyOneKind ? (
                      "Create network"
                    ) : (
                      "New network"
                    )}
                  </button>
                )}
                {guidance.canStartHotspot && (
                  <button
                    className="device-action"
                    disabled={busy}
                    title={
                      fiveGhz
                        ? "Shares your current connection on the 5 GHz band. It needs a connected network."
                        : "Shares your current connection. It can be faster, and it needs a connected network."
                    }
                    onClick={() =>
                      run("start_hotspot", undefined, { fiveGhz })
                    }
                  >
                    {guidance.busy === "start_hotspot" ? (
                      <>
                        <Spinner /> Creating…
                      </>
                    ) : onlyOneKind ? (
                      "Create network"
                    ) : fiveGhz ? (
                      "Hotspot (5 GHz)"
                    ) : (
                      "Hotspot"
                    )}
                  </button>
                )}
              </div>
              </>
            ) : (
              <p className="guidance-hint">
                This device cannot share a network.
              </p>
            )}

            {guidance.lastError && (
              <p className="guidance-error">{guidance.lastError}</p>
            )}

            {guidance.canJoinNetwork && (
              <>
                <button
                  type="button"
                  className="guidance-toggle"
                  aria-expanded={joinOpen}
                  onClick={() => setJoinOpen((open) => !open)}
                >
                  {joinOpen ? (
                    <ChevronDown size={14} />
                  ) : (
                    <ChevronRight size={14} />
                  )}
                  Join another device's network
                </button>

                {joinOpen && (
                  <form
                    className="guidance-panel"
                    onSubmit={(e) => {
                      e.preventDefault();
                      requestJoin({ ssid: ssid.trim(), passphrase });
                    }}
                  >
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
                        {guidance.busy === "join" ? (
                          <>
                            <Spinner /> Joining…
                          </>
                        ) : (
                          "Join"
                        )}
                      </button>
                      <button
                        type="button"
                        className="device-action"
                        onClick={() => setScanning((open) => !open)}
                      >
                        {scanning ? "Stop scanning" : "Scan a QR code"}
                      </button>
                    </div>
                    {scanning && (
                      <QrScanner
                        onScan={(credentials) => {
                          // A code carries everything: join right away.
                          setSsid(credentials.ssid);
                          setPassphrase(credentials.passphrase);
                          setScanning(false);
                          requestJoin(credentials);
                        }}
                      />
                    )}
                  </form>
                )}

                {pendingJoin && (
                  <>
                    <InfoLabel>
                      Joining <i>{pendingJoin.ssid}</i> can disconnect this
                      device from the network it is on now. Continue?
                    </InfoLabel>
                    <div className="guidance-actions">
                      <button
                        className="device-action"
                        disabled={busy}
                        onClick={() => {
                          run("join", pendingJoin);
                          setPendingJoin(null);
                        }}
                      >
                        Join anyway
                      </button>
                      <button
                        className="device-action"
                        onClick={() => setPendingJoin(null)}
                      >
                        Cancel
                      </button>
                    </div>
                  </>
                )}
              </>
            )}
          </div>
        )}
      </div>
    </div>
  );
}

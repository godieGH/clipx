import { useEffect, useRef, useState } from "react";
import { ChevronDown, ChevronRight } from "lucide-react";
import { listen } from "@tauri-apps/api/event";
import brandMark from "../../../../assets/clipx-brand-mark-circle.svg?url";
import type { NetworkActionName, NetworkGuidance } from "../types";
import { loadPrefs } from "../settings/prefs";

/** Keep in step with P2P_HINTS in the Android app (ClipxScreens.kt). */
const HINTS = [
  "Searching for nearby Clipx devices…",
  "Open Clipx on your other device too.",
  "Keep the Nearby Devices screen open on both devices.",
  "Keep the devices close together.",
];
const HINT_MS = 4000;

type Props = {
  guidance: NetworkGuidance;
  onAction: (action: NetworkActionName) => Promise<void>;
};

/**
 * Wi-Fi Direct P2P. The expanded card is the search session: collapsing,
 * leaving the screen or hiding the window ends the search, never a
 * connection. It shows no peers; devices come from ordinary discovery.
 */
export function P2pCard({ guidance, onAction }: Props) {
  const [enabled, setEnabled] = useState(() => loadPrefs().wifiDirectP2p);
  const [open, setOpen] = useState(false);
  const [visible, setVisible] = useState(
    () => document.visibilityState === "visible",
  );
  const [hint, setHint] = useState(0);
  const asked = useRef(false);
  const action = useRef(onAction);
  action.current = onAction;

  useEffect(() => {
    const unlisten = listen<boolean>("p2p-pref-changed", (e) => {
      setEnabled(e.payload);
      if (!e.payload) setOpen(false);
    });
    const onVisibility = () =>
      setVisible(document.visibilityState === "visible");
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      document.removeEventListener("visibilitychange", onVisibility);
      void unlisten.then((stop) => stop());
    };
  }, []);

  const shown = enabled && guidance.canWifiDirectP2p;
  const wanted = shown && open && visible;

  // Ask once per session, waiting out any other network action.
  useEffect(() => {
    if (!wanted || asked.current || guidance.busy !== "") return;
    asked.current = true;
    if (!guidance.p2pActive) void action.current("start_p2p");
  }, [wanted, guidance.busy, guidance.p2pActive]);

  useEffect(() => {
    if (!wanted) return;
    return () => {
      asked.current = false;
      void action.current("stop_p2p");
    };
  }, [wanted]);

  const searching = wanted && guidance.p2pActive;
  useEffect(() => {
    setHint(0);
    if (!searching) return;
    const timer = setInterval(
      () => setHint((i) => (i + 1) % HINTS.length),
      HINT_MS,
    );
    return () => clearInterval(timer);
  }, [searching]);

  if (!shown) return null;

  const connected =
    !guidance.groupExists &&
    guidance.links.some((l) => l.kind === "wifi_direct");
  let status = "Wi-Fi Direct P2P is not searching.";
  if (connected) status = "Connected through Wi-Fi Direct P2P.";
  else if (guidance.wifiRadio === "off")
    status = "Turn on Wi-Fi to use Wi-Fi Direct P2P.";
  else if (guidance.busy === "start_p2p") status = "Starting Wi-Fi Direct P2P…";
  else if (guidance.lastError) status = guidance.lastError;

  const rotating = searching && !connected;

  return (
    <div className="guidance-card">
      <button
        type="button"
        className="guidance-row guidance-row-button"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
      >
        <div className="guidance-row-text">
          <div className="guidance-title">Wi-Fi Direct P2P</div>
          <div className="guidance-hint">
            Helps Clipx find and connect to nearby devices directly, without
            joining credentials.
          </div>
        </div>
        <div className="guidance-trailing">
          {open ? <ChevronDown size={18} /> : <ChevronRight size={18} />}
        </div>
      </button>

      {open && (
        <div className="p2p-panel">
          {searching && (
            <div className="p2p-radar" aria-hidden="true">
              <span className="p2p-ring" />
              <span className="p2p-ring" />
              <span className="p2p-ring" />
              <img src={brandMark} alt="" />
            </div>
          )}
          {rotating ? (
            <>
              {/* All hints share one cell, so they cross over without a jump. */}
              <div className="p2p-hints" aria-hidden="true">
                {HINTS.map((text, i) => (
                  <p
                    key={text}
                    className={`guidance-hint p2p-hint${
                      i === hint
                        ? " is-on"
                        : i === (hint + HINTS.length - 1) % HINTS.length
                          ? " is-gone"
                          : ""
                    }`}
                  >
                    {text}
                  </p>
                ))}
              </div>
              <div className="p2p-dots" aria-hidden="true">
                {HINTS.map((text, i) => (
                  <span key={text} className={i === hint ? "is-on" : ""} />
                ))}
              </div>
              {/* Read once, not at every change of hint. */}
              <span className="p2p-sr" role="status">
                {HINTS.join(" ")}
              </span>
            </>
          ) : (
            <p className="guidance-hint p2p-status" key={status} role="status">
              {status}
            </p>
          )}
        </div>
      )}
    </div>
  );
}

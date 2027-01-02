import { useEffect, useState } from "react";
import { invoke } from "../diagnostics/invoke";

/** Topic ids are shared with the Android Help screen. */
export type HelpTopicId =
  | "discovery"
  | "firewall"
  | "no-network"
  | "vpn"
  | "p2p"
  | "pairing";

const TOPICS: { id: HelpTopicId; title: string; text: string }[] = [
  {
    id: "discovery",
    title: "The other device does not appear",
    text: "Check both devices are on the same network and Clipx is running on both. Turn off any VPN. Guest, office and public networks may stop devices from seeing each other; use a hotspot instead.",
  },
  {
    id: "firewall",
    title: "The firewall blocks Clipx",
    text: "Other devices cannot reach Clipx if this computer's firewall turns them away. Only devices on your local network need access.",
  },
  {
    id: "no-network",
    title: "No local network",
    text: "Turn Wi-Fi on or plug in a cable, on the same network as the other device, or share a network from one of them. Internet access is not needed.",
  },
  {
    id: "vpn",
    title: "A VPN is on",
    text: "A VPN can send traffic away from your local network. Turn it off while you use Clipx.",
  },
  {
    id: "p2p",
    title: "Wi-Fi Direct P2P does not connect",
    text: "Wi-Fi Direct P2P currently connects two Android phones. Keep both on Nearby Devices and accept the Android prompt. A connection stays after leaving the screen; turning the setting off ends it.",
  },
  {
    id: "pairing",
    title: "Pairing does not finish",
    text: "A request expires after about 90 seconds, so start again. Both devices must confirm the same code.",
  },
];

interface FirewallGuidance {
  platform: "windows" | "macos" | "linux";
  manager: string | null;
  configured: boolean | null;
  addCommands: string[];
  removeCommands: string[];
  note: string;
}

export function useFirewallGuidance(active: boolean) {
  const [guidance, setGuidance] = useState<FirewallGuidance | null>(null);
  useEffect(() => {
    if (!active) return;
    invoke<FirewallGuidance>("get_firewall_guidance")
      .then(setGuidance)
      .catch((e) => console.error("failed to read firewall guidance", e));
  }, [active]);
  return guidance;
}

export function FirewallCard({ guidance }: { guidance: FirewallGuidance }) {
  return (
    <div className="diagnostics-card">
      <span>Firewall: {guidance.manager ?? "not identified"}</span>
      {guidance.configured !== null && (
        <strong>
          {guidance.configured ? "Clipx rule found" : "Clipx rule not found"}
        </strong>
      )}
      <p>{guidance.note}</p>
      {guidance.addCommands.length > 0 && (
        <>
          <p>Clipx has not changed your firewall. To allow it, run:</p>
          <pre className="diagnostics-log">{guidance.addCommands.join("\n")}</pre>
        </>
      )}
      {guidance.removeCommands.length > 0 && (
        <details>
          <summary>How to undo</summary>
          <pre className="diagnostics-log">{guidance.removeCommands.join("\n")}</pre>
        </details>
      )}
    </div>
  );
}

export function HelpPanel({
  topic,
  onBack,
}: {
  topic: HelpTopicId;
  onBack: () => void;
}) {
  const firewall = useFirewallGuidance(true);
  return (
    <section className="diagnostics-screen">
      <div className="diagnostics-heading">
        <h2>Help</h2>
        <button className="word-button" onClick={onBack}>
          Open Diagnostics
        </button>
      </div>
      {TOPICS.map((t) => (
        <details key={t.id} className="diagnostics-card" open={t.id === topic}>
          <summary>{t.title}</summary>
          <p>{t.text}</p>
          {t.id === "firewall" && firewall && <FirewallCard guidance={firewall} />}
        </details>
      ))}
    </section>
  );
}

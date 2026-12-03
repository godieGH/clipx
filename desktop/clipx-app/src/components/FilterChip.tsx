import { FileIcon, ImageIcon, Link2, Type } from "lucide-react";

export type ClipKind = "text" | "image" | "file" | "link";

const FILTERS: { kind: ClipKind; label: string; icon: React.ReactNode }[] = [
  { kind: "text", label: "Text", icon: <Type size={13} /> },
  { kind: "image", label: "Images", icon: <ImageIcon size={13} /> },
  { kind: "file", label: "Files", icon: <FileIcon size={13} /> },
  { kind: "link", label: "Links", icon: <Link2 size={13} /> },
];

// Must match the SEND_* bits in clipx-core (device/types.rs).
const KIND_BITS: Record<ClipKind, number> = {
  text: 1,
  image: 2,
  file: 4,
  link: 8,
};

export function kindsToMask(kinds: ClipKind[]): number {
  return kinds.reduce((mask, k) => mask | KIND_BITS[k], 0);
}

export function maskToKinds(mask: number): ClipKind[] {
  return (Object.keys(KIND_BITS) as ClipKind[]).filter(
    (k) => (mask & KIND_BITS[k]) !== 0,
  );
}

export function FilterChips({
  value,
  onChange,
  disabled = false,
}: {
  value: ClipKind[];
  onChange: (next: ClipKind[]) => void;
  disabled?: boolean;
}) {
  const toggle = (k: ClipKind) =>
    onChange(value.includes(k) ? value.filter((x) => x !== k) : [...value, k]);

  return (
    <div
      className={`filter-chips ${disabled ? "disabled" : ""}`}
      role="group"
      aria-label="Filter sent items"
    >
      {FILTERS.map(({ kind, label, icon }) => {
        const on = value.includes(kind);
        return (
          <button
            key={kind}
            type="button"
            className={`filter-chip ${on ? "on" : ""}`}
            aria-pressed={on}
            disabled={disabled}
            onClick={() => toggle(kind)}
          >
            {icon}
            {label}
          </button>
        );
      })}
    </div>
  );
}
import { FileIcon, ImageIcon, Link2, Type } from "lucide-react";

export type ClipKind = "text" | "image" | "file" | "link";

const FILTERS: { kind: ClipKind; label: string; icon: React.ReactNode }[] = [
  { kind: "text", label: "Text", icon: <Type size={13} /> },
  { kind: "image", label: "Images", icon: <ImageIcon size={13} /> },
  { kind: "file", label: "Files", icon: <FileIcon size={13} /> },
  { kind: "link", label: "link", icon: <Link2 size={13} /> },
];

export function FilterChips({
  value,
  onChange,
}: {
  value: ClipKind[];
  onChange: (next: ClipKind[]) => void;
}) {
  const toggle = (k: ClipKind) =>
    onChange(value.includes(k) ? value.filter((x) => x !== k) : [...value, k]);

  return (
    <div className="filter-chips" role="group" aria-label="Filter sent items">
      {FILTERS.map(({ kind, label, icon }) => {
        const on = value.includes(kind);
        return (
          <button
            key={kind}
            type="button"
            className={`filter-chip ${on ? "on" : ""}`}
            aria-pressed={on}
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
import { useState } from "react";
import type { ReactNode } from "react";
import {
  ChevronDown,
  Copy,
  Download,
  ExternalLink,
  FolderOpen,
  ImageIcon,
  X,
} from "lucide-react";
import { COLLAPSE_THRESHOLD } from "../types";
import type { ClipItem, TransferProgress } from "../types";
import { formatDataSize, linkHost, timeAgo } from "../utils";
import { ScrollFade } from "./ScrollFade";
import { EmptyState } from "./DeviceParts";
import { MoreActionsMenu } from "./MoreActionsMenu";

export function ClipRow({
  item,
  onCopy,
  onRemove,
  onDownload,
  onSaveImage,
  onOpenLink,
  onReveal,
  transfer,
  nowMs,
}: {
  item: ClipItem;
  onCopy: (id: string) => void;
  onRemove: (id: string) => void;
  onDownload: (id: string) => void;
  onSaveImage: (id: string) => void;
  onOpenLink: (id: string) => void;
  onReveal: (path: string) => void;
  transfer?: TransferProgress;
  nowMs: number;
}) {
  const expired =
    item.kind === "file" &&
    !item.fileDownloaded &&
    !!item.fileExpiresAtMs &&
    nowMs >= item.fileExpiresAtMs;
  const transferActive =
    transfer?.state === "requesting" ||
    transfer?.state === "receiving" ||
    transfer?.state === "sending" ||
    transfer?.state === "saving";
  const transferPercent = transfer?.total
    ? Math.round((transfer.done / transfer.total) * 100)
    : 0;
  const disabled = expired || item.fileDownloaded || transferActive;
  const status =
    transfer?.state === "requesting"
      ? "Starting download…"
      : transfer?.state === "receiving"
        ? `Downloading · ${transferPercent}%`
        : transfer?.state === "saving"
          ? "Saving file…"
          : transfer?.state === "complete" || item.fileDownloaded
            ? "Downloaded"
            : transfer?.state === "failed"
              ? "Download failed · Retry"
              : expired
                ? "Offer expired"
                : "Available for download for up to 24 hours";

  return (
    <div className="clip-row">
      <div className="clip-main">
        <div className="clip-top">
          <div className="clip-text">
            <div className="clip-content">
              {item.kind === "image" ? (
                <span className="clip-image-label">
                  <ImageIcon size={14} />
                  Clipboard image
                </span>
              ) : item.kind === "link" ? (
                <>
                  <span className="clip-link-host">
                    <ExternalLink size={14} />
                    {linkHost(item.content) ?? "Link"}
                  </span>
                  <span className="clip-link-url">{item.content}</span>
                </>
              ) : (
                item.content
              )}
            </div>
            <div className="clip-meta">
              {item.sourceDevice} · {timeAgo(item.receivedAt)}
            </div>
          </div>
          <div className="clip-actions">
            {item.kind === "file" && !item.fileDownloaded && (
              <button
                className="icon-button"
                title={disabled ? status : "Download file"}
                onClick={() => onDownload(item.id)}
                disabled={disabled}
              >
                <Download size={15} />
              </button>
            )}
            {item.kind === "file" && item.fileDownloaded && (
              <MoreActionsMenu
                actions={[
                  ...(item.localFilePath
                    ? [
                        {
                          id: "reveal",
                          label: "Show in folder",
                          icon: <FolderOpen size={14} />,
                          onSelect: () => onReveal(item.localFilePath!),
                        },
                      ]
                    : []),
                ]}
              />
            )}
            {item.kind === "image" && (
              <MoreActionsMenu
                actions={[
                  {
                    id: "copy",
                    label: "Copy to clipboard",
                    icon: <Copy size={14} />,
                    onSelect: () => onCopy(item.id),
                  },
                  {
                    id: "save",
                    label: "Save image",
                    icon: <Download size={14} />,
                    onSelect: () => onSaveImage(item.id),
                  },
                ]}
              />
            )}
            {item.kind === "link" && (
              <MoreActionsMenu
                actions={[
                  {
                    id: "open",
                    label: "Open link",
                    icon: <ExternalLink size={14} />,
                    onSelect: () => onOpenLink(item.id),
                  },
                  {
                    id: "copy",
                    label: "Copy link",
                    icon: <Copy size={14} />,
                    onSelect: () => onCopy(item.id),
                  },
                ]}
              />
            )}
            {item.kind !== "file" && item.kind !== "image" && item.kind !== "link" && (
              <button
                className="icon-button"
                title="Copy to clipboard"
                onClick={() => onCopy(item.id)}
              >
                <Copy size={15} />
              </button>
            )}
            <button
              className="icon-button remove"
              title="Remove"
              onClick={() => onRemove(item.id)}
            >
              <X size={13} />
            </button>
          </div>
        </div>

        {item.kind === "file" && (
          <div className="file-inline">
            <div
              className="file-progress"
              aria-label={status}
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={
                transfer?.total
                  ? transferPercent
                  : item.fileDownloaded
                    ? 100
                    : undefined
              }
            >
              <span
                style={{
                  width: `${item.fileDownloaded ? 100 : transfer?.total ? transferPercent : 0}%`,
                }}
              />
            </div>
            <div className="file-status">
              <div className="file-status-text">{status}</div>
              <div className="file-size">
                {formatDataSize(item.fileSize ?? 0)}
              </div>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}

export function CollapsibleList<T>({
  items,
  renderItem,
  keyOf,
  emptyTitle,
  emptyHint,
}: {
  items: T[];
  renderItem: (item: T) => ReactNode;
  keyOf: (item: T) => string;
  emptyTitle: string;
  emptyHint: string;
}) {
  const [expanded, setExpanded] = useState(false);
  const hasOverflow = items.length > COLLAPSE_THRESHOLD;
  const visible =
    expanded || !hasOverflow ? items : items.slice(0, COLLAPSE_THRESHOLD);

  if (items.length === 0) {
    return <EmptyState title={emptyTitle} hint={emptyHint} />;
  }

  return (
    <div className="collapsible">
      <ScrollFade className="devices-scroll">
        <div
          className={`device-list ${hasOverflow && !expanded ? "faded" : ""}`}
        >
          {visible.map((item) => (
            <div key={keyOf(item)}>{renderItem(item)}</div>
          ))}
        </div>
      </ScrollFade>
      {hasOverflow && (
        <button
          className="collapse-toggle"
          onClick={() => setExpanded((e) => !e)}
          title={expanded ? "Show less" : "Show more"}
        >
          <ChevronDown
            size={14}
            style={{ transform: expanded ? "rotate(180deg)" : "none" }}
          />
        </button>
      )}
    </div>
  );
}

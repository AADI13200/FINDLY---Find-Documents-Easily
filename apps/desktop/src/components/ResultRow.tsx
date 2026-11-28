import { Star } from "lucide-react";
import { forwardRef } from "react";
import { fmtBytes, fmtDate, t } from "@/lib/i18n";
import type { FileRecord, SearchResult, Snippet } from "@/lib/types";
import { cn } from "@/lib/utils";
import { FileIcon } from "./FileIcon";

export function SnippetText({ snippet, className }: { snippet: Snippet; className?: string }) {
  // Rendered as text nodes only – document content is never injected as HTML.
  return (
    <span className={className}>
      {snippet.parts.map((p, i) => (p.highlight ? <mark key={i}>{p.text}</mark> : <span key={i}>{p.text}</span>))}
    </span>
  );
}

export function Confidence({ value, label }: { value: number; label: string }) {
  const bars = label === "high" ? 3 : label === "medium" ? 2 : 1;
  return (
    <span className="inline-flex items-center gap-1" title={`${t(`confidence.${label}`)} · ${(value * 100).toFixed(0)}%`} aria-label={t(`confidence.${label}`)}>
      <span className="flex items-end gap-[2px]">
        {[1, 2, 3].map((b) => (
          <span key={b} className={cn("w-[3px] rounded-full", b <= bars ? "bg-accent" : "bg-line-strong")} style={{ height: 4 + b * 3 }} />
        ))}
      </span>
    </span>
  );
}

function folderOf(f: FileRecord) {
  const rel = f.rel_path.replace(/\\/g, "/");
  const i = rel.lastIndexOf("/");
  return i > 0 ? rel.slice(0, i) : "";
}

export const ResultRow = forwardRef<HTMLDivElement, { r: SearchResult; selected: boolean; onSelect: () => void; onOpen: () => void }>(
  ({ r, selected, onSelect, onOpen }, ref) => {
    const f = r.file;
    const top = r.reasons[0];
    return (
      <div
        ref={ref}
        role="option"
        aria-selected={selected}
        onClick={onSelect}
        onDoubleClick={onOpen}
        className={cn(
          "group relative flex gap-3 rounded-lg px-3 py-2.5 cursor-default border border-transparent",
          selected ? "bg-active border-line" : "hover:bg-hover",
        )}
      >
        <FileIcon category={f.category} extension={f.extension} />
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2">
            <span className="truncate font-medium text-fg">{f.filename}</span>
            {f.starred && <Star className="size-3 shrink-0 fill-warn text-warn" />}
            <span className="ml-auto flex shrink-0 items-center gap-3 text-[11.5px] text-faint tabular-nums">
              <span>{fmtDate(f.modified_time)}</span>
              <Confidence value={r.confidence} label={r.confidence_label} />
            </span>
          </div>
          <div className="mt-0.5 flex items-center gap-1.5 text-[11.5px] text-faint">
            <span className="truncate">{folderOf(f) || "/"}</span>
            <span>·</span>
            <span className="shrink-0">{fmtBytes(f.size)}</span>
            {r.snippet?.locator && (
              <>
                <span>·</span>
                <span className="shrink-0">{r.snippet.locator}</span>
              </>
            )}
          </div>
          {r.snippet && r.snippet.parts.length > 0 && (
            <div className="mt-1 line-clamp-2 text-[12.5px] leading-[1.5] text-muted">
              <SnippetText snippet={r.snippet} />
            </div>
          )}
          {top && <div className="mt-1 truncate text-[11.5px] text-accent/90">{top.text}</div>}
        </div>
      </div>
    );
  },
);
ResultRow.displayName = "ResultRow";

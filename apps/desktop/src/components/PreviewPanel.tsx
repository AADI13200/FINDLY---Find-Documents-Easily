import { Share2, Calendar, Copy, ExternalLink, FileSearch, Folder, FolderOpen, HardDrive, Image as ImageIcon, MapPin, Sparkles, Star, Tag, ThumbsDown, Trash2, Type, History, ScanText, Quote, AlertTriangle } from "lucide-react";
import { useEffect, useState } from "react";
import { api, isAndroid, isTauri, os } from "@/lib/api";
import { fmtBytes, fmtDateTime, t } from "@/lib/i18n";
import { useEngine } from "@/lib/store";
import type { ChunkView, FileRecord, Reason, ReasonKind, SearchResult } from "@/lib/types";
import { Button } from "./ui/button";
import { Badge } from "./ui/badge";
import { Tooltip } from "./ui/tooltip";
import { FileIcon } from "./FileIcon";
import { Confidence, SnippetText } from "./ResultRow";

const REASON_ICON: Record<ReasonKind, typeof Tag> = {
  semantic: Sparkles, content: Quote, ocr: ScanText, phrase: Quote, filename: Type, location: MapPin,
  file_type: Tag, date: Calendar, feedback: History, recency: History,
};

function ReasonList({ reasons }: { reasons: Reason[] }) {
  return (
    <ul className="space-y-1.5">
      {reasons.map((r, i) => {
        const Icon = REASON_ICON[r.kind] ?? Tag;
        return (
          <li key={i} className="flex gap-2 text-[12.5px] text-fg">
            <Icon className="mt-[2px] size-3.5 shrink-0 text-accent" strokeWidth={2} />
            <span>{r.text}</span>
          </li>
        );
      })}
    </ul>
  );
}

function Meta({ icon: Icon, label, value }: { icon: typeof Tag; label: string; value: React.ReactNode }) {
  return (
    <div className="flex items-start gap-2 py-1 text-[12.5px]">
      <Icon className="mt-[2px] size-3.5 shrink-0 text-faint" />
      <span className="w-20 shrink-0 text-faint">{label}</span>
      <span className="min-w-0 flex-1 break-words text-fg" data-selectable>{value}</span>
    </div>
  );
}

function metaEntries(f: FileRecord): [string, string][] {
  const m = f.metadata ?? {};
  const out: [string, string][] = [];
  if (m.width && m.height) out.push(["Dimensions", `${m.width} × ${m.height}`]);
  if (m.pages) out.push(["Pages", String(m.pages)]);
  if (m.slides) out.push(["Slides", String(m.slides)]);
  if (Array.isArray(m.sheets)) out.push(["Sheets", (m.sheets as string[]).join(", ")]);
  if (m.title) out.push(["Title", String(m.title)]);
  if (m.author) out.push(["Author", String(m.author)]);
  if (m.taken_at) out.push(["Taken", String(m.taken_at)]);
  if (m.camera) out.push(["Camera", String(m.camera)]);
  return out;
}

export function PreviewPanel({ result, file, query, onRemoved, onChanged }: { result?: SearchResult; file: FileRecord; query?: string; onRemoved?: () => void; onChanged?: () => void }) {
  const { toast } = useEngine();
  const [chunks, setChunks] = useState<ChunkView[] | null>(null);
  const [img, setImg] = useState<string | null>(null);
  const [showAll, setShowAll] = useState(false);
  const [starred, setStarred] = useState(file.starred);
  const [dups, setDups] = useState<FileRecord[]>([]);

  useEffect(() => {
    setChunks(null); setImg(null); setShowAll(false); setStarred(file.starred);
    api.fileContent(file.id, 40).then(setChunks).catch(() => setChunks([]));
    api.duplicates(file.id).then(setDups).catch(() => setDups([]));
    if (file.category === "image") api.previewImage(file.id).then((r) => setImg(r.data_url)).catch(() => setImg(null));
  }, [file.id, file.starred, file.category]);

  const act = async (fn: () => Promise<unknown>, ok?: string) => {
    try {
      await fn();
      if (ok) toast(ok);
    } catch (e) {
      toast(String((e as Error).message ?? e));
    }
  };
  const open = () => act(async () => {
    await os.open(file.id);
    if (query) await api.feedback(file.id, query, 1);
  });

  const visible = chunks ? (showAll ? chunks : chunks.slice(0, 3)) : [];
  return (
    <div className="flex h-full flex-col">
      <div className="border-b border-line p-4">
        <div className="flex items-start gap-3">
          <FileIcon category={file.category} extension={file.extension} size="lg" />
          <div className="min-w-0 flex-1">
            <div className="break-words text-[14px] font-semibold leading-snug" data-selectable>{file.filename}</div>
            <div className="mt-0.5 break-all text-[11.5px] text-faint" data-selectable>{file.path}</div>
          </div>
        </div>
        <div className="mt-3 flex flex-wrap gap-1">
          <Button size="sm" onClick={open} disabled={!isTauri}>
            <ExternalLink /> {t("preview.open")}
          </Button>
          {isAndroid ? (
            <Button size="sm" variant="secondary" onClick={() => act(() => os.share(file.id))} disabled={!isTauri}>
              <Share2 /> Share
            </Button>
          ) : (
            <Button size="sm" variant="secondary" onClick={() => act(() => os.reveal(file.id))} disabled={!isTauri}>
              <FolderOpen /> {t("preview.reveal")}
            </Button>
          )}
          <Tooltip content={t("preview.copy")}>
            <Button size="icon-sm" variant="secondary" aria-label={t("preview.copy")} onClick={() => act(() => os.copyPath(file), t("preview.copied"))}>
              <Copy />
            </Button>
          </Tooltip>
          <Tooltip content={starred ? t("preview.unstar") : t("preview.star")}>
            <Button size="icon-sm" variant="secondary" aria-label={t("preview.star")} onClick={() => act(async () => { await api.setStarred(file.id, !starred); setStarred(!starred); onChanged?.(); })}>
              <Star className={starred ? "fill-warn text-warn" : ""} />
            </Button>
          </Tooltip>
          {query && (
            <Tooltip content={t("preview.not_relevant")}>
              <Button size="icon-sm" variant="secondary" aria-label={t("preview.not_relevant")} onClick={() => act(() => api.feedback(file.id, query, -1), "Thanks — this result will rank lower for this search.")}>
                <ThumbsDown />
              </Button>
            </Tooltip>
          )}
          <Tooltip content={t("preview.remove")}>
            <Button size="icon-sm" variant="secondary" aria-label={t("preview.remove")} onClick={() => act(async () => { await api.removeFile(file.id); onRemoved?.(); }, "Removed from index. The file itself was not touched.")}>
              <Trash2 />
            </Button>
          </Tooltip>
        </div>
      </div>

      <div className="flex-1 space-y-5 overflow-y-auto p-4">
        {result && result.reasons.length > 0 && (
          <section>
            <h3 className="mb-2 flex items-center gap-2 text-[11.5px] font-medium uppercase tracking-wider text-faint">
              {t("preview.why")} <Confidence value={result.confidence} label={result.confidence_label} />
              <span className="normal-case tracking-normal">{t(`confidence.${result.confidence_label}`)}</span>
            </h3>
            <ReasonList reasons={result.reasons} />
            {result.snippet && result.snippet.parts.length > 0 && (
              <blockquote className="mt-3 rounded-md border border-line bg-subtle px-3 py-2 text-[12.5px] leading-relaxed text-muted" data-selectable>
                {result.snippet.locator && <div className="mb-1 text-[11px] font-medium text-faint">{result.snippet.locator}</div>}
                <SnippetText snippet={result.snippet} />
              </blockquote>
            )}
          </section>
        )}

        {file.category === "image" && img && (
          <section>
            <img src={img} alt={file.filename} className="max-h-64 w-full rounded-md border border-line bg-subtle object-contain" />
          </section>
        )}

        <section>
          <h3 className="mb-1 text-[11.5px] font-medium uppercase tracking-wider text-faint">{t("preview.details")}</h3>
          <Meta icon={Tag} label="Type" value={<span className="inline-flex items-center gap-1.5">{file.extension ? file.extension.toUpperCase() : "—"} <Badge>{file.category}</Badge></span>} />
          <Meta icon={HardDrive} label="Size" value={fmtBytes(file.size)} />
          <Meta icon={Calendar} label="Modified" value={fmtDateTime(file.modified_time)} />
          <Meta icon={Calendar} label="Created" value={fmtDateTime(file.created_time)} />
          <Meta icon={Folder} label="Folder" value={file.path.slice(0, Math.max(file.path.length - file.filename.length - 1, 0)) || "/"} />
          <Meta icon={FileSearch} label="Indexed" value={`${fmtDateTime(file.last_indexed_at)} · ${file.extraction_status.replace("_", " ")}`} />
          {metaEntries(file).map(([k, v]) => <Meta key={k} icon={ImageIcon} label={k} value={v} />)}
          {file.error_message && (
            <div className="mt-2 flex gap-2 rounded-md bg-warn/10 px-2.5 py-2 text-[12px] text-fg">
              <AlertTriangle className="mt-[1px] size-3.5 shrink-0 text-warn" /> {file.error_message}
            </div>
          )}
        </section>

        {dups.length > 0 && (
          <section>
            <h3 className="mb-1 text-[11.5px] font-medium uppercase tracking-wider text-faint">{t("preview.duplicates")} · {dups.length}</h3>
            {dups.slice(0, 5).map((d) => (
              <div key={d.id} className="truncate py-0.5 text-[12px] text-muted" title={d.path}>{d.path}</div>
            ))}
          </section>
        )}

        <section>
          <h3 className="mb-2 text-[11.5px] font-medium uppercase tracking-wider text-faint">{t("preview.content")}</h3>
          {chunks === null ? (
            <div className="h-16 animate-pulse rounded-md bg-subtle" />
          ) : chunks.length === 0 ? (
            <p className="text-[12.5px] text-faint">{t("preview.no_content")}</p>
          ) : (
            <div className="space-y-2">
              {visible.map((c) => (
                <div key={c.chunk_index} className="rounded-md border border-line px-3 py-2">
                  {(c.locator || c.source !== "content") && (
                    <div className="mb-1 text-[11px] font-medium text-faint">{[c.locator, c.source === "ocr" ? "OCR" : null].filter(Boolean).join(" · ")}</div>
                  )}
                  <p className="whitespace-pre-wrap text-[12.5px] leading-relaxed text-muted" data-selectable>{c.text}</p>
                </div>
              ))}
              {chunks.length > 3 && (
                <Button size="sm" variant="ghost" onClick={() => setShowAll(!showAll)}>
                  {showAll ? "Show less" : `Show ${chunks.length - 3} more sections`}
                </Button>
              )}
            </div>
          )}
        </section>
      </div>
    </div>
  );
}

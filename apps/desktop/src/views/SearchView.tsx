import { AlertCircle, Info, SearchX, Sparkles, Zap } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, os } from "@/lib/api";
import { fmtNumber, t } from "@/lib/i18n";
import { useShortcuts } from "@/lib/shortcuts";
import { useEngine } from "@/lib/store";
import type { SearchResponse, SortBy, UiFilters } from "@/lib/types";
import { Badge } from "@/components/ui/badge";
import { Select } from "@/components/ui/select";
import { ResultRow } from "@/components/ResultRow";
import { PreviewPanel } from "@/components/PreviewPanel";
import { PreviewPane } from "@/components/PreviewPane";
import { useCompact } from "@/lib/layout";

const TYPES = ["document", "spreadsheet", "presentation", "image", "code", "data"];

function rangeFor(v: string): [number | null, number | null] {
  const now = Date.now() / 1000;
  if (v === "week") return [now - 7 * 86400, null];
  if (v === "month") return [now - 30 * 86400, null];
  if (v === "year") return [now - 365 * 86400, null];
  return [null, null];
}

export function SearchView({ query, onFocusSearch }: { query: string; onFocusSearch: () => void }) {
  const { version, caps, folders, toast } = useEngine();
  const [resp, setResp] = useState<SearchResponse | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [sel, setSel] = useState(0);
  const [sort, setSort] = useState<SortBy>("relevance");
  const [type, setType] = useState("");
  const [when, setWhen] = useState("");
  const [folder, setFolder] = useState("");
  const seq = useRef(0);
  const rowRefs = useRef<(HTMLDivElement | null)[]>([]);
  const compact = useCompact();
  const [previewOpen, setPreviewOpen] = useState(false);

  const filters: UiFilters = useMemo(() => {
    const [from, to] = rangeFor(when);
    return { categories: type ? [type] : [], extensions: [], folder_ids: folder ? [Number(folder)] : [], modified_from: from, modified_to: to };
  }, [type, when, folder]);

  const run = useCallback(async () => {
    const my = ++seq.current;
    if (!query.trim()) return;
    setLoading(true);
    try {
      // Fast lexical pass first so results appear instantly, then the semantic pass refines them.
      const fast = await api.search(query, { filters, sort, semantic: false });
      if (my !== seq.current) return;
      setResp(fast); setError(null);
      if (caps?.semantic) {
        const full = await api.search(query, { filters, sort, semantic: true });
        if (my !== seq.current) return;
        setResp(full);
      }
    } catch (e) {
      if (my === seq.current) setError(String((e as Error).message ?? e));
    } finally {
      if (my === seq.current) setLoading(false);
    }
  }, [query, filters, sort, caps?.semantic]);

  useEffect(() => { setSel(0); }, [query, filters, sort]);
  useEffect(() => { run(); }, [run, version]);

  // Record the search in history once the user pauses typing.
  useEffect(() => {
    if (!query.trim()) return;
    const id = window.setTimeout(() => { api.search(query, { filters, sort, semantic: false, record_history: true, limit: 1 }).catch(() => {}); }, 1500);
    return () => window.clearTimeout(id);
  }, [query, filters, sort]);

  const results = resp?.results ?? [];
  const current = results[Math.min(sel, results.length - 1)];

  useEffect(() => { rowRefs.current[sel]?.scrollIntoView({ block: "nearest" }); }, [sel]);

  const safe = (fn: () => Promise<unknown>, ok?: string) => fn().then(() => ok && toast(ok)).catch((e) => toast(String(e?.message ?? e)));
  useShortcuts({
    next: () => setSel((s) => Math.min(s + 1, Math.max(results.length - 1, 0))),
    prev: () => setSel((s) => Math.max(s - 1, 0)),
    open: () => current && safe(async () => { await os.open(current.file.id); await api.feedback(current.file.id, query, 1); }),
    reveal: () => current && safe(() => os.reveal(current.file.id)),
    "copy-path": () => current && safe(() => os.copyPath(current.file), t("preview.copied")),
    star: () => current && safe(() => api.setStarred(current.file.id, !current.file.starred)),
  }, [results, current, query]);

  const p = resp?.parsed;
  return (
    <div className="flex min-h-0 flex-1">
      <div className="flex min-w-0 flex-1 flex-col">
        <div className="flex items-center gap-2 overflow-x-auto border-b border-line px-3 py-2 sm:flex-wrap sm:px-4">
          <Select value={type} onChange={(e) => setType(e.target.value)} aria-label="File type">
            <option value="">{t("search.filter.any_type")}</option>
            {TYPES.map((c) => <option key={c} value={c}>{t(`cat.${c}`)}</option>)}
          </Select>
          <Select value={when} onChange={(e) => setWhen(e.target.value)} aria-label="Modified">
            <option value="">{t("search.filter.any_time")}</option>
            <option value="week">{t("search.filter.week")}</option>
            <option value="month">{t("search.filter.month")}</option>
            <option value="year">{t("search.filter.year")}</option>
          </Select>
          {folders.length > 1 && (
            <Select value={folder} onChange={(e) => setFolder(e.target.value)} aria-label="Folder">
              <option value="">{t("search.filter.any_folder")}</option>
              {folders.map((f) => <option key={f.id} value={f.id}>{f.path.split(/[\\/]/).pop()}</option>)}
            </Select>
          )}
          <Select value={sort} onChange={(e) => setSort(e.target.value as SortBy)} aria-label="Sort">
            {(["relevance", "modified", "name", "size"] as SortBy[]).map((s) => <option key={s} value={s}>{t(`search.sort.${s}`)}</option>)}
          </Select>
          <div className="ml-auto flex shrink-0 items-center gap-2 text-[11.5px] text-faint tabular-nums">
            {resp && (
              <>
                <span>{results.length === 1 ? t("search.result") : t("search.results", { count: fmtNumber(results.length) })}</span>
                <span>·</span>
                <span>{t("search.took", { ms: resp.took_ms })}</span>
                <Badge tone={resp.semantic_used ? "accent" : "neutral"} title={resp.semantic_used ? "Semantic + keyword ranking" : "Keyword, filename and metadata ranking (no embedding model active)"}>
                  {resp.semantic_used ? <Sparkles /> : <Zap />} {resp.semantic_used ? t("search.semantic_on") : t("search.semantic_off")}
                </Badge>
              </>
            )}
            {loading && <span className="size-1.5 animate-pulse rounded-full bg-accent" aria-label="Searching" />}
          </div>
        </div>

        {p && (p.file_type || p.date || p.location.length > 0 || resp!.corrections.length > 0 || resp!.relaxed_notice) && (
          <div className="flex flex-wrap items-center gap-1.5 px-4 pt-2.5 text-[12px] text-muted">
            <span className="text-faint">Understood:</span>
            {p.file_type && <Badge tone="accent">{p.strict ? "" : "maybe "}{p.file_type.label}</Badge>}
            {p.date && <Badge tone="accent">{p.date.field === "created" ? "created" : "modified"} {p.date.label}</Badge>}
            {p.location.map((l) => <Badge key={l} tone="accent">in {l}</Badge>)}
            {p.terms.length > 0 && <Badge>{p.terms.join(" ")}</Badge>}
            {resp!.corrections.map((c) => <span key={c.from} className="text-faint">· {t("search.also", c)}</span>)}
            {resp!.relaxed_notice && (
              <span className="flex items-center gap-1 text-warn"><Info className="size-3.5" /> {resp!.relaxed_notice}</span>
            )}
          </div>
        )}

        <div className="min-h-0 flex-1 overflow-y-auto p-2" role="listbox" aria-label="Search results">
          {error && (
            <div className="m-4 flex items-center gap-2 rounded-md bg-danger/10 p-3 text-[12.5px] text-danger"><AlertCircle className="size-4" /> {error}</div>
          )}
          {resp && results.length === 0 && !loading && (
            <div className="mx-auto mt-20 max-w-sm text-center">
              <SearchX className="mx-auto size-8 text-faint" strokeWidth={1.5} />
              <div className="mt-3 font-medium">{t("search.none", { query })}</div>
              <p className="mt-1 text-[12.5px] text-muted">{t("search.none.hint")}</p>
              <button className="mt-3 text-[12.5px] text-accent hover:underline" onClick={onFocusSearch}>Edit search</button>
            </div>
          )}
          {results.map((r, i) => (
            <ResultRow key={r.file.id} ref={(el) => { rowRefs.current[i] = el; }} r={r} selected={i === sel} onSelect={() => { setSel(i); if (compact) setPreviewOpen(true); }} onOpen={() => safe(() => os.open(r.file.id))} />
          ))}
        </div>
      </div>
      {current && (
        <PreviewPane compact={compact} open={!compact || previewOpen} onClose={() => setPreviewOpen(false)} title={current.file.filename}>
          <PreviewPanel key={current.file.id} result={current} file={current.file} query={query} onRemoved={() => { setPreviewOpen(false); run(); }} onChanged={run} />
        </PreviewPane>
      )}
    </div>
  );
}

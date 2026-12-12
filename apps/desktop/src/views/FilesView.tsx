import { useEffect, useState } from "react";
import { api, os } from "@/lib/api";
import { fmtBytes, fmtDate, fmtNumber, t } from "@/lib/i18n";
import { useEngine } from "@/lib/store";
import type { FileRecord } from "@/lib/types";
import { cn } from "@/lib/utils";
import { Select } from "@/components/ui/select";
import { Button } from "@/components/ui/button";
import { FileIcon } from "@/components/FileIcon";
import { PreviewPanel } from "@/components/PreviewPanel";
import { PreviewPane } from "@/components/PreviewPane";
import { useCompact } from "@/lib/layout";

const PAGE = 100;

export function FilesView({ category, starred, initial }: { category?: string; starred?: boolean; initial?: FileRecord | null }) {
  const { version } = useEngine();
  const [files, setFiles] = useState<FileRecord[]>([]);
  const [order, setOrder] = useState("modified");
  const [sel, setSel] = useState<FileRecord | null>(initial ?? null);
  const [more, setMore] = useState(true);
  const compact = useCompact();

  const load = async (offset: number) => {
    const page = await api.listFiles({ category, starred, order, limit: PAGE, offset });
    setMore(page.length === PAGE);
    setFiles((prev) => (offset === 0 ? page : [...prev, ...page]));
  };
  useEffect(() => { load(0).catch(() => {}); /* eslint-disable-next-line */ }, [category, starred, order, version]);
  useEffect(() => { if (initial) setSel(initial); }, [initial]);

  const title = starred ? t("nav.starred") : category ? t(`cat.${category}`) : t("nav.all");
  return (
    <div className="flex min-h-0 flex-1">
      <div className="flex min-w-0 flex-1 flex-col">
        <div className="flex items-center gap-3 border-b border-line px-4 py-2">
          <h1 className="text-[13.5px] font-semibold">{title}</h1>
          <span className="text-[12px] text-faint tabular-nums">{fmtNumber(files.length)}{more ? "+" : ""}</span>
          <Select className="ml-auto" value={order} onChange={(e) => setOrder(e.target.value)} aria-label="Sort">
            <option value="modified">{t("search.sort.modified")}</option>
            <option value="indexed">Recently indexed</option>
            <option value="name">{t("search.sort.name")}</option>
            <option value="size">{t("search.sort.size")}</option>
          </Select>
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto p-2">
          {files.length === 0 && <div className="p-8 text-center text-[13px] text-faint">{starred ? "Star files from their preview to keep them here." : "No files here yet."}</div>}
          {files.map((f) => (
            <div key={f.id} onClick={() => setSel(f)} onDoubleClick={() => os.open(f.id).catch(() => {})}
              className={cn("flex items-center gap-3 rounded-md px-3 py-2.5 sm:py-1.5 cursor-default", sel?.id === f.id ? "bg-active" : "hover:bg-hover")}>
              <FileIcon category={f.category} extension={f.extension} size="sm" />
              <span className="min-w-0 flex-1 truncate">{f.filename}</span>
              <span className="hidden w-[38%] truncate text-[12px] text-faint lg:block">{f.rel_path}</span>
              <span className="hidden w-16 text-right text-[12px] text-faint tabular-nums sm:block">{fmtBytes(f.size)}</span>
              <span className="w-24 text-right text-[12px] text-faint tabular-nums">{fmtDate(f.modified_time)}</span>
            </div>
          ))}
          {more && files.length > 0 && <div className="p-3 text-center"><Button variant="ghost" size="sm" onClick={() => load(files.length)}>Load more</Button></div>}
        </div>
      </div>
      {sel && (
        <PreviewPane compact={compact} open onClose={() => setSel(null)} title={sel.filename}>
          <PreviewPanel key={sel.id} file={sel} onRemoved={() => { setSel(null); load(0); }} onChanged={() => load(0)} />
        </PreviewPane>
      )}
    </div>
  );
}

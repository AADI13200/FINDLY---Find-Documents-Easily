import { ArrowUpRight, FolderPlus, ShieldCheck } from "lucide-react";
import { useEffect, useState } from "react";
import { api, os } from "@/lib/api";
import { fmtDate, fmtNumber, t } from "@/lib/i18n";
import { useEngine } from "@/lib/store";
import type { FileRecord } from "@/lib/types";
import { Button } from "@/components/ui/button";
import { FileIcon } from "@/components/FileIcon";

const EXAMPLES = [
  "PDF about machine learning",
  "Excel files from October",
  "Screenshot showing an error message",
  "Presentation about cloud computing",
  "Documents modified last week",
  "\"words I remember exactly\"",
];

function FileList({ title, files, onPick }: { title: string; files: FileRecord[]; onPick: (f: FileRecord) => void }) {
  return (
    <section>
      <h2 className="mb-2 text-[11.5px] font-medium uppercase tracking-wider text-faint">{title}</h2>
      {files.length === 0 ? (
        <div className="rounded-lg border border-dashed border-line p-4 text-[12.5px] text-faint">Nothing yet.</div>
      ) : (
        <div className="space-y-px">
          {files.map((f) => (
            <button key={f.id} onClick={() => onPick(f)} onDoubleClick={() => os.open(f.id).catch(() => {})} className="flex w-full items-center gap-2.5 rounded-md px-2 py-1.5 text-left hover:bg-hover cursor-default">
              <FileIcon category={f.category} extension={f.extension} size="sm" />
              <span className="min-w-0 flex-1 truncate text-[13px]">{f.filename}</span>
              <span className="shrink-0 text-[11.5px] text-faint tabular-nums">{fmtDate(f.modified_time)}</span>
            </button>
          ))}
        </div>
      )}
    </section>
  );
}

export function Onboarding() {
  const { refresh, toast } = useEngine();
  const add = async () => {
    const picked = await os.pickFolders();
    for (const p of picked) {
      try { await api.addFolder(p); } catch (e) { toast(String((e as Error).message ?? e)); }
    }
    await refresh();
  };
  return (
    <div className="mx-auto mt-10 max-w-md text-center animate-in">
      <div className="mx-auto flex size-12 items-center justify-center rounded-xl bg-accent-soft text-accent"><FolderPlus className="size-6" /></div>
      <h1 className="mt-4 text-[18px] font-semibold">{t("empty.title")}</h1>
      <p className="mt-2 text-[13px] text-muted">{t("empty.body")}</p>
      <Button className="mt-5" onClick={add}><FolderPlus /> {t("empty.cta")}</Button>
      <div className="mt-6 flex items-center justify-center gap-1.5 text-[12px] text-faint">
        <ShieldCheck className="size-3.5 text-ok" /> Index stored only on this device. Works offline.
      </div>
    </div>
  );
}

export function HomeView({ onExample, onPickFile }: { onExample: (q: string) => void; onPickFile: (f: FileRecord) => void }) {
  const { folders, version, progress, stats } = useEngine();
  const [recent, setRecent] = useState<FileRecord[]>([]);
  const [indexed, setIndexed] = useState<FileRecord[]>([]);
  useEffect(() => {
    api.listFiles({ order: "modified", limit: 7 }).then(setRecent).catch(() => {});
    api.listFiles({ order: "indexed", limit: 7 }).then(setIndexed).catch(() => {});
  }, [version]);

  if (folders.length === 0) return <Onboarding />;
  return (
    <div className="mx-auto w-full max-w-[860px] px-6 pb-10 animate-in">
      <div className="mb-6">
        <h2 className="mb-2 text-[11.5px] font-medium uppercase tracking-wider text-faint">{t("home.try")}</h2>
        <div className="flex flex-wrap gap-1.5">
          {EXAMPLES.map((e) => (
            <button key={e} onClick={() => onExample(e)} className="group inline-flex h-7 items-center gap-1 rounded-full border border-line bg-elev px-3 text-[12.5px] text-muted hover:border-line-strong hover:text-fg cursor-default">
              {e} <ArrowUpRight className="size-3 opacity-0 transition-opacity group-hover:opacity-100" />
            </button>
          ))}
        </div>
      </div>
      <div className="grid gap-6 md:grid-cols-2">
        <FileList title={t("home.recent_files")} files={recent} onPick={onPickFile} />
        <FileList title={t("home.recently_indexed")} files={indexed} onPick={onPickFile} />
      </div>
      <section className="mt-6 rounded-lg border border-line bg-elev p-4">
        <h2 className="text-[11.5px] font-medium uppercase tracking-wider text-faint">{t("home.activity")}</h2>
        <div className="mt-3 grid grid-cols-2 gap-4 sm:grid-cols-4">
          {[
            ["Files", stats?.files ?? 0],
            ["Searchable text sections", stats?.chunks ?? 0],
            ["Waiting", progress?.pending ?? 0],
            ["Need attention", stats?.failed ?? 0],
          ].map(([k, v]) => (
            <div key={k as string}>
              <div className="text-[20px] font-semibold tabular-nums">{fmtNumber(v as number)}</div>
              <div className="text-[12px] text-faint">{k}</div>
            </div>
          ))}
        </div>
      </section>
    </div>
  );
}

import { AlertTriangle, CheckCircle2, Loader2, Pause, Play, RefreshCw, RotateCcw, Square, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import { api } from "@/lib/api";
import { fmtDate, fmtNumber, t } from "@/lib/i18n";
import { useEngine } from "@/lib/store";
import type { IndexError } from "@/lib/types";
import { Button } from "@/components/ui/button";
import { AddFoldersButton } from "@/components/AddFolders";
import { Badge } from "@/components/ui/badge";
import { Switch } from "@/components/ui/switch";
import { Dialog, DialogContent, DialogClose } from "@/components/ui/dialog";
import { Tooltip } from "@/components/ui/tooltip";

export function IndexingView() {
  const { progress, folders, stats, refresh, toast, version } = useEngine();
  const [errors, setErrors] = useState<IndexError[]>([]);
  const [removing, setRemoving] = useState<number | null>(null);
  useEffect(() => { api.errors(100).then(setErrors).catch(() => {}); }, [version]);

  const act = (fn: () => Promise<unknown>, ok?: string) => fn().then(() => { if (ok) toast(ok); refresh(); }).catch((e) => toast(String(e?.message ?? e)));
  const state = progress?.state ?? "idle";
  const busy = state !== "idle" && state !== "paused";

  return (
    <div className="min-h-0 flex-1 overflow-y-auto">
      <div className="mx-auto max-w-[860px] space-y-6 p-4 sm:p-6 animate-in">
        <section className="rounded-lg border border-line bg-elev p-4">
          <div className="flex flex-wrap items-center gap-3">
            {busy ? <Loader2 className="size-5 animate-spin text-accent" /> : state === "paused" ? <Pause className="size-5 text-warn" /> : <CheckCircle2 className="size-5 text-ok" />}
            <div>
              <div className="font-semibold">{t(`status.${state}`)}</div>
              <div className="text-[12px] text-faint">
                {state === "scanning" && progress?.scanning_folder ? `${progress.scanning_folder} · ${fmtNumber(progress.scanned)} found` : null}
                {state === "indexing" && `${t("status.pending", { n: fmtNumber(progress?.pending ?? 0) })}${progress?.files_per_minute ? ` · ${Math.round(progress.files_per_minute)} files/min` : ""}${progress?.current_file ? ` · ${progress.current_file}` : ""}`}
                {state === "embedding" && `${fmtNumber(progress?.embeddings_pending ?? 0)} text sections left`}
                {state === "idle" && `${fmtNumber(stats?.indexed ?? 0)} of ${fmtNumber(stats?.files ?? 0)} files indexed`}
              </div>
            </div>
            <div className="ml-auto flex flex-wrap justify-end gap-1.5">
              {state === "paused" ? (
                <Button size="sm" variant="secondary" onClick={() => act(api.resume)}><Play /> {t("action.resume")}</Button>
              ) : (
                <Button size="sm" variant="secondary" onClick={() => act(api.pause)} disabled={!busy}><Pause /> {t("action.pause")}</Button>
              )}
              <Tooltip content="Stop the current scan and clear the queue. Indexed files stay searchable.">
                <Button size="sm" variant="secondary" onClick={() => act(api.cancel)} disabled={!busy}><Square /> {t("action.cancel")}</Button>
              </Tooltip>
              <Button size="sm" variant="secondary" onClick={() => act(api.rescanAll, "Rescanning folders…")}><RefreshCw /> {t("action.rescan")}</Button>
            </div>
          </div>
        </section>

        <section>
          <div className="mb-2 flex items-center">
            <h2 className="text-[11.5px] font-medium uppercase tracking-wider text-faint">Indexed folders</h2>
            <AddFoldersButton size="sm" className="ml-auto" />
          </div>
          <div className="divide-y divide-line rounded-lg border border-line bg-elev">
            {folders.length === 0 && <div className="p-4 text-[13px] text-faint">No folders yet. FINDLY never indexes your whole computer — you choose exactly what it can see.</div>}
            {folders.map((f) => (
              <div key={f.id} className="flex items-center gap-3 px-4 py-3">
                <Switch checked={f.enabled} onCheckedChange={(v) => act(() => api.setFolderEnabled(f.id, v))} aria-label={`Include ${f.path} in search`} />
                <div className="min-w-0 flex-1">
                  <div className="truncate text-[13px] font-medium" title={f.path}>{f.path.split(/[\\/]/).filter(Boolean).pop() ?? f.path}</div>
                  <div className="truncate text-[11.5px] text-faint" title={f.path}>{f.path}</div>
                  <div className="mt-0.5 flex flex-wrap items-center gap-x-2 gap-y-1 text-[12px] text-faint">
                    <span>{fmtNumber(f.indexed_count)} / {fmtNumber(f.file_count)} files</span>
                    {f.failed_count > 0 && <Badge tone="warn">{f.failed_count} need attention</Badge>}
                    <Badge tone={f.status === "error" ? "danger" : f.status === "idle" ? "ok" : "neutral"}>{f.status}</Badge>
                    {f.indexed_at && <span>updated {fmtDate(f.indexed_at)}</span>}
                  </div>
                  {f.last_error && <div className="mt-1 text-[12px] text-danger">{f.last_error}</div>}
                </div>
                <Tooltip content="Rescan for changes"><Button size="icon-sm" variant="ghost" aria-label="Rescan" onClick={() => act(() => api.reindexFolder(f.id), "Rescanning…")}><RefreshCw /></Button></Tooltip>
                <Tooltip content="Re-extract every file (e.g. after enabling OCR)"><Button size="icon-sm" variant="ghost" aria-label="Re-extract" onClick={() => act(() => api.reindexFolder(f.id, true), "Re-extracting all files…")}><RotateCcw /></Button></Tooltip>
                <Tooltip content="Remove from index"><Button size="icon-sm" variant="ghost" aria-label="Remove folder" onClick={() => setRemoving(f.id)}><Trash2 /></Button></Tooltip>
              </div>
            ))}
          </div>
        </section>

        <section>
          <div className="mb-2 flex items-center">
            <h2 className="text-[11.5px] font-medium uppercase tracking-wider text-faint">Files that need attention</h2>
            {errors.length > 0 && <Button size="sm" variant="secondary" className="ml-auto" onClick={() => act(api.retryFailed, "Retrying failed files…")}><RotateCcw /> {t("action.retry")}</Button>}
          </div>
          {errors.length === 0 ? (
            <div className="rounded-lg border border-line bg-elev p-4 text-[13px] text-faint">No problems. Every file was read successfully.</div>
          ) : (
            <div className="divide-y divide-line rounded-lg border border-line bg-elev">
              {errors.map((e) => (
                <div key={e.file_id} className="flex gap-3 px-4 py-2.5">
                  <AlertTriangle className="mt-0.5 size-4 shrink-0 text-warn" />
                  <div className="min-w-0">
                    <div className="truncate text-[12.5px]" title={e.path}>{e.path}</div>
                    <div className="text-[12px] text-muted">{e.error}</div>
                  </div>
                </div>
              ))}
            </div>
          )}
          <p className="mt-2 text-[12px] text-faint">Files with errors are still findable by name, type, folder and date. Error messages never include file contents.</p>
        </section>
      </div>

      <Dialog open={removing !== null} onOpenChange={(o) => !o && setRemoving(null)}>
        <DialogContent title="Remove this folder from FINDLY?" description="Its files will disappear from search results and their index data will be deleted. The folder and files on your disk are not touched.">
          <div className="flex justify-end gap-2">
            <DialogClose asChild><Button variant="secondary">Cancel</Button></DialogClose>
            <Button variant="danger" onClick={() => { const id = removing!; setRemoving(null); act(() => api.removeFolder(id), "Folder removed from index."); }}>Remove folder</Button>
          </div>
        </DialogContent>
      </Dialog>
    </div>
  );
}

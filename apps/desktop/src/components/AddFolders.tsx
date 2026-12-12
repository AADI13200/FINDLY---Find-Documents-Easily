import { Check, FolderPlus, ShieldCheck } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { api, isAndroid, os, type StorageStatus } from "@/lib/api";
import { useEngine } from "@/lib/store";
import { cn } from "@/lib/utils";
import { Button, type ButtonProps } from "./ui/button";
import { Dialog, DialogClose, DialogContent } from "./ui/dialog";
import { Input } from "./ui/input";

/**
 * "Add folders" button. Desktop: the system folder picker.
 * Android: there is no folder picker that gives real paths, so FINDLY asks for file access
 * once and then offers the common folders that exist on the phone, plus any path.
 */
export function AddFoldersButton({ label = "Add folders", ...props }: { label?: string } & ButtonProps) {
  const { refresh, toast, folders } = useEngine();
  const [open, setOpen] = useState(false);

  const add = async (paths: string[]) => {
    let added = 0;
    for (const p of paths) {
      try { await api.addFolder(p); added++; } catch (e) { toast(String((e as Error).message ?? e)); }
    }
    if (added) toast(added === 1 ? "Folder added — indexing started." : `${added} folders added — indexing started.`);
    await refresh();
  };

  const onClick = async () => {
    if (isAndroid) return setOpen(true);
    const picked = await os.pickFolders();
    if (picked.length) await add(picked);
  };

  return (
    <>
      <Button onClick={onClick} {...props}><FolderPlus /> {label}</Button>
      {isAndroid && (
        <Dialog open={open} onOpenChange={setOpen}>
          <DialogContent title="Choose folders to search" description="FINDLY reads them on this phone to build a private index. Files are never moved, changed or uploaded.">
            <AndroidChooser existing={folders.map((f) => f.path)} onDone={async (paths) => { setOpen(false); await add(paths); }} />
          </DialogContent>
        </Dialog>
      )}
    </>
  );
}

function AndroidChooser({ existing, onDone }: { existing: string[]; onDone: (paths: string[]) => void }) {
  const [status, setStatus] = useState<StorageStatus | null>(null);
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const [custom, setCustom] = useState("");
  const [customTouched, setCustomTouched] = useState(false);

  const load = useCallback(() => os.storageStatus().then((s) => {
    setStatus(s);
    setCustom((c) => c || (s.root ? `${s.root}/` : ""));
  }).catch(() => {}), []);

  useEffect(() => {
    load();
    // Returning from the system settings screen: check again.
    const onVisible = () => { if (document.visibilityState === "visible") load(); };
    document.addEventListener("visibilitychange", onVisible);
    window.addEventListener("focus", load);
    return () => { document.removeEventListener("visibilitychange", onVisible); window.removeEventListener("focus", load); };
  }, [load]);

  if (!status) return <div className="h-24 animate-pulse rounded-md bg-subtle" />;

  if (!status.granted) {
    return (
      <div className="space-y-3 text-[13px]">
        <div className="flex gap-2.5 rounded-lg bg-subtle p-3">
          <ShieldCheck className="mt-0.5 size-4 shrink-0 text-ok" />
          <p className="text-muted">
            Android needs you to allow <b className="text-fg">“All files access”</b> so FINDLY can read your documents.
            FINDLY only reads the folders you choose next, works offline, and never uploads anything.
          </p>
        </div>
        <ol className="list-decimal space-y-1 pl-5 text-muted">
          <li>Tap <b className="text-fg">Allow access</b>.</li>
          <li>Turn on <b className="text-fg">Allow access to manage all files</b> for FINDLY.</li>
          <li>Press back to return here.</li>
        </ol>
        <div className="flex justify-end gap-2">
          <Button variant="secondary" onClick={load}>I've allowed it</Button>
          <Button onClick={() => os.requestStorage()}>Allow access</Button>
        </div>
      </div>
    );
  }

  const toggle = (p: string) => setChosen((s) => { const n = new Set(s); if (n.has(p)) n.delete(p); else n.add(p); return n; });
  // The path box is pre-filled with the storage root; it only counts once the user edits it.
  const customClean = custom.trim().replace(/\/+$/, "") || "/";
  const useCustom = customTouched && customClean.startsWith("/") && customClean !== "/" && !chosen.has(customClean);
  const paths = [...chosen, ...(useCustom ? [customClean] : [])];

  return (
    <div className="space-y-3">
      {status.suggestions.length > 0 && (
        <div className="divide-y divide-line rounded-lg border border-line">
          {status.suggestions.map((s) => {
            const already = existing.includes(s.path);
            const on = chosen.has(s.path);
            return (
              <button key={s.path} disabled={already} onClick={() => toggle(s.path)}
                className={cn("flex w-full items-center gap-3 px-3 py-3 text-left disabled:opacity-60", on && "bg-accent-soft")}>
                <span className={cn("flex size-5 shrink-0 items-center justify-center rounded border", on || already ? "border-accent bg-accent text-accent-fg" : "border-line-strong")}>
                  {(on || already) && <Check className="size-3.5" />}
                </span>
                <span className="min-w-0">
                  <span className="block text-[13.5px] font-medium">{s.label}{already && <span className="font-normal text-faint"> · added</span>}</span>
                  <span className="block truncate text-[11.5px] text-faint">{s.path.replace(status.root, "") || "/"}</span>
                </span>
              </button>
            );
          })}
        </div>
      )}
      <div>
        <label className="mb-1 block text-[12px] text-faint" htmlFor="custom-folder">Another folder (full path)</label>
        <Input id="custom-folder" value={custom} onChange={(e) => { setCustom(e.target.value); setCustomTouched(true); }} spellCheck={false} autoCapitalize="off" autoCorrect="off" />
        <p className="mt-1 text-[11.5px] text-faint">Tip: adding the whole phone storage also indexes app caches. Choosing specific folders is faster.</p>
      </div>
      <div className="flex justify-end gap-2">
        <DialogClose asChild><Button variant="secondary">Cancel</Button></DialogClose>
        <Button disabled={paths.length === 0} onClick={() => onDone(paths)}>Add {paths.length > 0 ? paths.length : ""} folder{paths.length === 1 ? "" : "s"}</Button>
      </div>
    </div>
  );
}

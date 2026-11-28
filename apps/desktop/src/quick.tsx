// Compact launcher window opened by the global shortcut.
import { StrictMode, useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { CornerDownLeft, Maximize2 } from "lucide-react";
import "./styles/globals.css";
import { api, onTauriEvent, os } from "./lib/api";
import { fmtDate, t } from "./lib/i18n";
import { initTheme } from "./lib/theme";
import { useDebounced } from "./lib/store";
import type { SearchResult } from "./lib/types";
import { FileIcon } from "./components/FileIcon";
import { SearchBar } from "./components/SearchBar";
import { SnippetText } from "./components/ResultRow";
import { Kbd } from "./components/ui/kbd";
import { cn } from "./lib/utils";

initTheme();

function Quick() {
  const [q, setQ] = useState("");
  const dq = useDebounced(q, 90);
  const [results, setResults] = useState<SearchResult[]>([]);
  const [sel, setSel] = useState(0);
  const ref = useRef<HTMLInputElement>(null);

  useEffect(() => {
    let un: (() => void) | undefined;
    onTauriEvent("findly://quick-opened", () => { setQ(""); setSel(0); ref.current?.focus(); }).then((u) => (un = u));
    return () => un?.();
  }, []);
  useEffect(() => {
    if (!dq.trim()) { setResults([]); return; }
    let live = true;
    api.search(dq, { limit: 6, semantic: false }).then((r) => live && (setResults(r.results), setSel(0))).catch(() => {});
    return () => { live = false; };
  }, [dq]);

  const open = async (r?: SearchResult) => {
    if (!r) return;
    await os.open(r.file.id).catch(() => {});
    api.feedback(r.file.id, dq, 1).catch(() => {});
    os.hideQuick();
  };
  const onKey = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown") { e.preventDefault(); setSel((s) => Math.min(s + 1, results.length - 1)); }
    else if (e.key === "ArrowUp") { e.preventDefault(); setSel((s) => Math.max(s - 1, 0)); }
    else if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); os.showMain(q); }
    else if (e.key === "Enter") { e.preventDefault(); open(results[sel]); }
    else if (e.key === "Escape") { e.preventDefault(); os.hideQuick(); }
  };

  return (
    <div className="flex h-full flex-col overflow-hidden rounded-xl border border-line bg-bg p-2" onKeyDown={onKey}>
      <SearchBar ref={ref} value={q} onChange={setQ} autoFocus />
      <div className="mt-1 min-h-0 flex-1 overflow-y-auto">
        {results.map((r, i) => (
          <div key={r.file.id} onMouseEnter={() => setSel(i)} onClick={() => open(r)}
            className={cn("flex gap-3 rounded-lg px-3 py-2 cursor-default", i === sel && "bg-active")}>
            <FileIcon category={r.file.category} extension={r.file.extension} />
            <div className="min-w-0 flex-1">
              <div className="flex items-center gap-2"><span className="truncate font-medium">{r.file.filename}</span><span className="ml-auto shrink-0 text-[11.5px] text-faint">{fmtDate(r.file.modified_time)}</span></div>
              {r.snippet ? <div className="truncate text-[12px] text-muted"><SnippetText snippet={r.snippet} /></div> : <div className="truncate text-[12px] text-faint">{r.file.rel_path}</div>}
            </div>
          </div>
        ))}
        {dq && results.length === 0 && <div className="p-6 text-center text-[12.5px] text-faint">{t("search.none", { query: dq })}</div>}
      </div>
      <div className="flex items-center gap-3 border-t border-line px-2 pt-2 text-[11.5px] text-faint">
        <span className="flex items-center gap-1"><CornerDownLeft className="size-3" /> open</span>
        <span className="flex items-center gap-1"><Kbd keys="Mod+Enter" /> <Maximize2 className="size-3" /> full app</span>
        <span className="ml-auto flex items-center gap-1"><Kbd keys="Escape" /> close</span>
      </div>
    </div>
  );
}

createRoot(document.getElementById("root")!).render(<StrictMode><Quick /></StrictMode>);

import { AlertTriangle } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { isTauri, onTauriEvent } from "@/lib/api";
import { t } from "@/lib/i18n";
import { useShortcuts } from "@/lib/shortcuts";
import { useDebounced, useEngine } from "@/lib/store";
import type { FileRecord } from "@/lib/types";
import { TooltipProvider } from "@/components/ui/tooltip";
import { Sidebar, type View } from "@/components/Sidebar";
import { SearchBar } from "@/components/SearchBar";
import { SearchView } from "@/views/SearchView";
import { HomeView } from "@/views/HomeView";
import { FilesView } from "@/views/FilesView";
import { IndexingView } from "@/views/IndexingView";
import { SettingsView } from "@/views/SettingsView";

export default function App() {
  const { error, toastMsg, folders } = useEngine();
  const [view, setView] = useState<View>({ name: "home" });
  const [query, setQuery] = useState("");
  const [picked, setPicked] = useState<FileRecord | null>(null);
  const debounced = useDebounced(query, 110);
  const inputRef = useRef<HTMLInputElement>(null);
  const searching = debounced.trim().length > 0;

  const focusSearch = () => {
    if (view.name !== "home") setView({ name: "home" });
    requestAnimationFrame(() => inputRef.current?.focus());
  };

  useShortcuts({
    "focus-search": focusSearch,
    "focus-search-slash": focusSearch,
    escape: () => {
      if (query) setQuery("");
      else inputRef.current?.blur();
    },
    settings: () => setView({ name: "settings" }),
  }, [query, view]);

  // Quick-search window can hand a query to the main window.
  useEffect(() => {
    let un: (() => void) | undefined;
    onTauriEvent<string>("findly://search", (q) => { setView({ name: "home" }); setQuery(q); }).then((u) => (un = u));
    return () => un?.();
  }, []);

  const showSearchHeader = view.name === "home";
  return (
    <TooltipProvider>
      <div className="flex h-full">
        <Sidebar view={view} setView={(v) => { setView(v); if (v.name !== "home") setPicked(null); }} inSearch={searching}
          onSearchHistory={(q) => { setView({ name: "home" }); setQuery(q); }} />
        <main className="flex min-w-0 flex-1 flex-col">
          {!isTauri && (
            <div className="border-b border-line bg-accent-soft px-4 py-1 text-center text-[11.5px] text-accent">
              Development preview in a browser, connected to the real engine via <code className="font-mono">findly serve</code>. Opening files needs the desktop app.
            </div>
          )}
          {error && (
            <div className="flex items-center gap-2 border-b border-line bg-danger/10 px-4 py-2 text-[12.5px] text-danger">
              <AlertTriangle className="size-4" /> Cannot reach the FINDLY engine: {error}
            </div>
          )}
          {showSearchHeader && folders.length > 0 && (
            <div className={searching ? "border-b border-line px-4 py-3" : "mx-auto w-full max-w-[860px] px-6 pb-8 pt-[12vh]"}>
              {!searching && (
                <div className="mb-5">
                  <h1 className="text-[22px] font-semibold tracking-tight">{t("app.tagline")}</h1>
                  <p className="mt-1 text-[13.5px] text-muted">Describe the file the way you remember it — what's inside, what kind of file, roughly when, or where you saved it.</p>
                </div>
              )}
              <SearchBar ref={inputRef} value={query} onChange={setQuery} large={!searching} autoFocus />
            </div>
          )}
          {view.name === "home" && searching && <SearchView query={debounced} onFocusSearch={focusSearch} />}
          {view.name === "home" && !searching && (
            picked ? <FilesView initial={picked} /> : <div className="min-h-0 flex-1 overflow-y-auto"><HomeView onExample={setQuery} onPickFile={(f) => { setPicked(f); }} /></div>
          )}
          {view.name === "files" && <FilesView category={view.category} starred={view.starred} />}
          {view.name === "indexing" && <IndexingView />}
          {view.name === "settings" && <SettingsView initialTab={view.tab} />}
        </main>
      </div>
      {toastMsg && (
        <div role="status" className="fixed bottom-4 left-1/2 z-50 -translate-x-1/2 rounded-lg bg-fg px-3.5 py-2 text-[12.5px] text-bg shadow-panel animate-in">{toastMsg}</div>
      )}
    </TooltipProvider>
  );
}

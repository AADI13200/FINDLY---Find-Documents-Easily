import { AlertTriangle, Download, Menu, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { isAndroid, isTauri, onTauriEvent, updates, type AvailableUpdate } from "@/lib/api";
import { useCompact } from "@/lib/layout";
import { LogoMark } from "@/components/Logo";
import { StatusDot } from "@/components/StatusPill";
import { t } from "@/lib/i18n";
import { useShortcuts } from "@/lib/shortcuts";
import { useDebounced, useEngine } from "@/lib/store";
import type { FileRecord } from "@/lib/types";
import { TooltipProvider } from "@/components/ui/tooltip";
import { Button } from "@/components/ui/button";
import { Sidebar, type View } from "@/components/Sidebar";
import { SearchBar } from "@/components/SearchBar";
import { SearchView } from "@/views/SearchView";
import { HomeView } from "@/views/HomeView";
import { FilesView } from "@/views/FilesView";
import { IndexingView } from "@/views/IndexingView";
import { SettingsView } from "@/views/SettingsView";

/** Checks for a newer release on startup and every 6 hours (desktop: signed self-update;
 * Android: offers the new APK from GitHub). */
function UpdateBanner() {
  const [update, setUpdate] = useState<AvailableUpdate | null>(null);
  const [state, setState] = useState<"idle" | "installing" | "error">("idle");
  const [hidden, setHidden] = useState(false);

  useEffect(() => {
    if (!isTauri) return;
    const check = () => updates.check().then((u) => u && setUpdate(u)).catch(() => { /* offline: try later */ });
    const first = window.setTimeout(check, 5000);
    const every = window.setInterval(check, 6 * 60 * 60 * 1000);
    return () => { window.clearTimeout(first); window.clearInterval(every); };
  }, []);

  if (!update || hidden) return null;
  const install = async () => {
    setState("installing");
    try {
      await updates.install(update);
      if (isAndroid) setState("idle");
    } catch {
      setState("error");
    }
  };
  const label = state === "installing"
    ? (isAndroid ? "Opening the download…" : `Installing FINDLY ${update.version}… FINDLY will restart automatically.`)
    : state === "error" ? "The update could not be installed. Please try again later."
    : isAndroid ? `FINDLY ${update.version} is available. Download it, then open the file to install.`
    : `FINDLY ${update.version} is available.`;
  return (
    <div className="flex items-center gap-3 border-b border-line bg-accent-soft px-4 py-2 text-[12.5px] text-fg" role="status">
      <Download className="size-4 shrink-0 text-accent" />
      <span className="min-w-0">{label}</span>
      {state !== "installing" && (
        <Button size="sm" className="ml-auto shrink-0" onClick={install}>{isAndroid ? "Download" : "Update now"}</Button>
      )}
      {state !== "installing" && (
        <button onClick={() => setHidden(true)} className="shrink-0 rounded-md p-1 text-faint hover:bg-hover hover:text-fg" aria-label="Dismiss">
          <X className="size-3.5" />
        </button>
      )}
    </div>
  );
}

export default function App() {
  const { error, toastMsg, folders } = useEngine();
  const [view, setView] = useState<View>({ name: "home" });
  const [query, setQuery] = useState("");
  const [picked, setPicked] = useState<FileRecord | null>(null);
  const debounced = useDebounced(query, 110);
  const inputRef = useRef<HTMLInputElement>(null);
  const searching = debounced.trim().length > 0;
  const compact = useCompact();
  const [drawer, setDrawer] = useState(false);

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
      <div className="flex h-full pt-[env(safe-area-inset-top)]">
        {(!compact || drawer) && (
          <>
            {compact && <div className="fixed inset-0 z-40 bg-black/40 animate-in" onClick={() => setDrawer(false)} aria-hidden />}
            <div className={compact ? "fixed inset-y-0 left-0 z-50 flex bg-bg pt-[env(safe-area-inset-top)] shadow-panel animate-in" : "flex"}>
              <Sidebar view={view} setView={(v) => { setView(v); setDrawer(false); if (v.name !== "home") setPicked(null); }} inSearch={searching}
                onSearchHistory={(q) => { setDrawer(false); setView({ name: "home" }); setQuery(q); }} />
            </div>
          </>
        )}
        <main className="flex min-w-0 flex-1 flex-col">
          {compact && (
            <div className="flex h-12 shrink-0 items-center gap-2 border-b border-line px-2">
              <button onClick={() => setDrawer(true)} className="rounded-md p-2 text-muted hover:bg-hover" aria-label="Open menu"><Menu className="size-5" /></button>
              <button onClick={() => { setView({ name: "home" }); setPicked(null); }} className="flex items-center gap-2" aria-label="Home">
                <LogoMark size={20} /><span className="text-[14px] font-semibold tracking-[0.06em]">FINDLY</span>
              </button>
              <span className="ml-auto pr-2"><StatusDot onClick={() => setView({ name: "indexing" })} /></span>
            </div>
          )}
          <UpdateBanner />
          {!isTauri && !compact && (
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
            <div className={searching ? "border-b border-line px-3 py-2.5 sm:px-4 sm:py-3" : compact ? "w-full px-4 pb-4 pt-6" : "mx-auto w-full max-w-[860px] px-6 pb-8 pt-[12vh]"}>
              {!searching && (
                <div className="mb-5">
                  <h1 className={compact ? "text-[19px] font-semibold tracking-tight" : "text-[22px] font-semibold tracking-tight"}>{t("app.tagline")}</h1>
                  <p className="mt-1 text-[13.5px] text-muted">Describe the file the way you remember it — what's inside, what kind of file, roughly when, or where you saved it.</p>
                </div>
              )}
              <SearchBar ref={inputRef} value={query} onChange={setQuery} large={!searching && !compact} autoFocus={!compact} />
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
        <div role="status" className="fixed bottom-[max(1rem,env(safe-area-inset-bottom))] left-1/2 max-w-[calc(100vw-32px)] z-50 -translate-x-1/2 rounded-lg bg-fg px-3.5 py-2 text-[12.5px] text-bg shadow-panel animate-in">{toastMsg}</div>
      )}
    </TooltipProvider>
  );
}

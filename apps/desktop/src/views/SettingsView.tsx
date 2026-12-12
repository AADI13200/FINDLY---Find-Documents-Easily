import { Database, Download, Keyboard, Lock, Monitor, Moon, Plus, Sparkles, Sun, Trash2, X } from "lucide-react";
import { useEffect, useState } from "react";
import { api, appVersion, isAndroid, isTauri, onTauriEvent, os, updates } from "@/lib/api";
import { useCompact } from "@/lib/layout";
import { fmtBytes, fmtNumber, t } from "@/lib/i18n";
import { SHORTCUTS } from "@/lib/shortcuts";
import { useEngine } from "@/lib/store";
import { getTheme, setTheme, type Theme } from "@/lib/theme";
import type { AppConfig, Exclusion, ModelStatus, StorageInfo } from "@/lib/types";
import { cn } from "@/lib/utils";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Input } from "@/components/ui/input";
import { Kbd } from "@/components/ui/kbd";
import { Select } from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { Dialog, DialogClose, DialogContent } from "@/components/ui/dialog";
import { IndexingView } from "./IndexingView";

const TABS = ["folders", "exclusions", "indexing", "search", "models", "privacy", "appearance", "shortcuts", "storage", "about"] as const;
type Tab = (typeof TABS)[number];
const TAB_LABEL: Record<Tab, string> = {
  folders: "Indexed folders", exclusions: "Exclusions", indexing: "Indexing", search: "Search", models: "AI models",
  privacy: "Privacy", appearance: "Appearance", shortcuts: "Keyboard shortcuts", storage: "Storage & index", about: "About",
};

function Row({ title, desc, children }: { title: string; desc?: React.ReactNode; children: React.ReactNode }) {
  return (
    <div className="flex flex-wrap items-start gap-x-6 gap-y-2 border-b border-line py-3.5 last:border-0">
      <div className="min-w-0 flex-1">
        <div className="text-[13px] font-medium">{title}</div>
        {desc && <div className="mt-0.5 text-[12px] text-muted">{desc}</div>}
      </div>
      <div className="shrink-0">{children}</div>
    </div>
  );
}

function Card({ children }: { children: React.ReactNode }) {
  return <div className="rounded-lg border border-line bg-elev px-4">{children}</div>;
}

export function SettingsView({ initialTab }: { initialTab?: string }) {
  const [tab, setTab] = useState<Tab>((TABS as readonly string[]).includes(initialTab ?? "") ? (initialTab as Tab) : "folders");
  const compact = useCompact();
  // Global shortcuts and the semantic model are desktop features.
  const tabs = TABS.filter((k) => !(isAndroid && (k === "shortcuts" || k === "models")));
  return (
    <div className={cn("flex min-h-0 flex-1", compact && "flex-col")}>
      <nav className={compact ? "flex shrink-0 gap-1 overflow-x-auto border-b border-line px-2 py-2" : "w-[200px] shrink-0 space-y-px border-r border-line p-2"} aria-label="Settings sections">
        {tabs.map((k) => (
          <button key={k} onClick={() => setTab(k)} className={cn(
            "flex items-center rounded-md text-[13px] text-muted hover:bg-hover hover:text-fg cursor-default",
            compact ? "h-8 shrink-0 whitespace-nowrap px-3" : "h-7 w-full px-2",
            tab === k && "bg-active text-fg",
          )}>
            {TAB_LABEL[k]}
          </button>
        ))}
      </nav>
      {tab === "folders" ? <IndexingView /> : (
        <div className="min-h-0 flex-1 overflow-y-auto">
          <div className="mx-auto max-w-[720px] p-4 sm:p-6 animate-in">
            <h1 className="mb-4 text-[16px] font-semibold">{TAB_LABEL[tab]}</h1>
            {tab === "exclusions" && <Exclusions />}
            {tab === "indexing" && <IndexingSettings />}
            {tab === "search" && <SearchSettings />}
            {tab === "models" && <Models />}
            {tab === "privacy" && <Privacy />}
            {tab === "appearance" && <Appearance />}
            {tab === "shortcuts" && <Shortcuts />}
            {tab === "storage" && <Storage />}
            {tab === "about" && <About />}
          </div>
        </div>
      )}
    </div>
  );
}

function useConfig(): [AppConfig | null, (fn: (c: AppConfig) => void) => void] {
  const { config, saveConfig, toast } = useEngine();
  const update = (fn: (c: AppConfig) => void) => {
    if (!config) return;
    const next: AppConfig = structuredClone(config);
    fn(next);
    saveConfig(next).catch((e) => toast(String(e?.message ?? e)));
  };
  return [config, update];
}

function Exclusions() {
  const { toast, config, version } = useEngine();
  const [list, setList] = useState<Exclusion[]>([]);
  const [kind, setKind] = useState<Exclusion["kind"]>("extension");
  const [value, setValue] = useState("");
  const load = () => api.exclusions().then(setList).catch(() => {});
  useEffect(() => { load(); }, [version]);
  const add = async () => {
    if (!value.trim()) return;
    try { await api.addExclusion(kind, value.trim()); setValue(""); load(); } catch (e) { toast(String((e as Error).message)); }
  };
  return (
    <div className="space-y-4">
      <p className="text-[12.5px] text-muted">Excluded items are never read. Adding an exclusion also removes matching files already in the index.</p>
      <div className="flex gap-2">
        <Select value={kind} onChange={(e) => setKind(e.target.value as Exclusion["kind"])} aria-label="Exclusion type">
          <option value="extension">File extension</option>
          <option value="name">Folder or file name</option>
          <option value="path">Full path</option>
        </Select>
        <Input value={value} onChange={(e) => setValue(e.target.value)} onKeyDown={(e) => e.key === "Enter" && add()}
          placeholder={kind === "extension" ? "e.g. log" : kind === "name" ? "e.g. node_modules" : "e.g. C:\\Users\\me\\Documents\\Private"} />
        <Button onClick={add}><Plus /> Add</Button>
      </div>
      <Card>
        {list.length === 0 && <div className="py-3.5 text-[13px] text-faint">No custom exclusions.</div>}
        {list.map((x) => (
          <div key={x.id} className="flex items-center gap-3 border-b border-line py-2.5 last:border-0">
            <Badge>{x.kind}</Badge>
            <span className="min-w-0 flex-1 truncate text-[13px]" title={x.value}>{x.value}</span>
            <Button size="icon-sm" variant="ghost" aria-label="Remove exclusion" onClick={() => api.removeExclusion(x.id).then(load)}><X /></Button>
          </div>
        ))}
      </Card>
      <div>
        <div className="mb-1.5 text-[12px] font-medium text-faint">Always skipped</div>
        <div className="flex flex-wrap gap-1">{config?.indexer.default_excluded_dirs.map((d) => <Badge key={d}>{d}</Badge>)}<Badge>hidden files</Badge><Badge>Office lock files</Badge></div>
      </div>
    </div>
  );
}

function IndexingSettings() {
  const [cfg, update] = useConfig();
  const { caps } = useEngine();
  if (!cfg) return null;
  return (
    <Card>
      <Row title="Indexing intensity" desc="How much CPU FINDLY may use while indexing. Low is best on battery.">
        <Select value={cfg.indexer.intensity} onChange={(e) => update((c) => { c.indexer.intensity = e.target.value as AppConfig["indexer"]["intensity"]; })}>
          <option value="low">Low</option>
          <option value="balanced">Balanced</option>
          <option value="high">High</option>
        </Select>
      </Row>
      <Row title="Maximum file size" desc="Larger files are found by name and details only.">
        <div className="flex items-center gap-2">
          <Input type="number" min={1} max={4096} className="w-20" value={cfg.indexer.max_file_size_mb}
            onChange={(e) => update((c) => { c.indexer.max_file_size_mb = Math.max(1, Number(e.target.value) || 1); })} />
          <span className="text-[12px] text-muted">MB</span>
        </div>
      </Row>
      <Row title="Read text in images (OCR)" desc={caps?.ocr ? (isAndroid ? "Uses Android's on-device text recognition (ML Kit). Nothing is uploaded." : "Uses the bundled Tesseract engine, on this device.") : "OCR engine not found. Image text will not be indexed."}>
        <Switch checked={cfg.indexer.ocr_enabled} disabled={!caps?.ocr} onCheckedChange={(v) => update((c) => { c.indexer.ocr_enabled = v; })} />
      </Row>
      {!isAndroid && <Row title="OCR languages" desc="Tesseract language codes joined with +, for example eng+deu+hin.">
        <Input className="w-40" defaultValue={cfg.indexer.ocr_languages} onBlur={(e) => update((c) => { c.indexer.ocr_languages = e.target.value; })} />
      </Row>}
      <Row title="Index hidden files" desc="Files and folders starting with a dot.">
        <Switch checked={cfg.indexer.index_hidden} onCheckedChange={(v) => update((c) => { c.indexer.index_hidden = v; })} />
      </Row>
      <Row title="Follow symbolic links" desc="Off by default: links can point outside your chosen folders.">
        <Switch checked={cfg.indexer.follow_symlinks} onCheckedChange={(v) => update((c) => { c.indexer.follow_symlinks = v; })} />
      </Row>
    </Card>
  );
}

function SearchSettings() {
  const [cfg, update] = useConfig();
  const { toast } = useEngine();
  if (!cfg) return null;
  return (
    <>
      <Card>
        <Row title="Keep search history" desc="Recent searches are stored locally and shown in the sidebar.">
          <Switch checked={cfg.privacy.keep_search_history} onCheckedChange={(v) => update((c) => { c.privacy.keep_search_history = v; })} />
        </Row>
        <Row title="Clear search history">
          <Button variant="secondary" size="sm" onClick={() => api.clearHistory().then(() => toast("Search history cleared."))}>Clear</Button>
        </Row>
      </Card>
      <h2 className="mb-2 mt-6 text-[13px] font-semibold">Ranking weights</h2>
      <p className="mb-3 text-[12.5px] text-muted">Advanced. How much each signal contributes to the score. Changes apply to the next search. Evaluate changes with <code className="font-mono text-[12px]">findly eval</code>.</p>
      <Card>
        {(["w_semantic", "w_bm25", "w_coverage", "w_filename", "w_phrase", "w_type", "w_date", "w_location", "w_recency", "w_feedback"] as const).map((k) => (
          <Row key={k} title={k.replace("w_", "").replace("bm25", "keyword relevance (BM25)").replace("coverage", "all words matched")}>
            <div className="flex items-center gap-2">
              <input type="range" min={0} max={0.6} step={0.01} value={cfg.ranking[k] ?? 0} className="w-36 accent-[var(--accent)]"
                onChange={(e) => update((c) => { c.ranking[k] = Number(e.target.value); })} aria-label={k} />
              <span className="w-9 text-right text-[12px] tabular-nums text-muted">{(cfg.ranking[k] ?? 0).toFixed(2)}</span>
            </div>
          </Row>
        ))}
      </Card>
    </>
  );
}

function Models() {
  const { caps, toast, refresh } = useEngine();
  const [models, setModels] = useState<ModelStatus[]>([]);
  const [progress, setProgress] = useState<Record<string, number>>({});
  const [confirm, setConfirm] = useState<ModelStatus | null>(null);
  const load = () => api.models().then(setModels).catch(() => {});
  useEffect(() => {
    load();
    let un: (() => void) | undefined;
    onTauriEvent<{ id: string; done: number; total: number }>("findly://model-progress", (p) => setProgress((s) => ({ ...s, [p.id]: p.done / Math.max(p.total, 1) }))).then((u) => (un = u));
    return () => un?.();
  }, []);
  const install = async (m: ModelStatus) => {
    setConfirm(null);
    try { setProgress((s) => ({ ...s, [m.spec.id]: 0 })); await os.installModel(m.spec.id); toast("Model installed. Building the semantic index in the background."); }
    catch (e) { toast(String((e as Error).message)); }
    finally { setProgress((s) => { const n = { ...s }; delete n[m.spec.id]; return n; }); load(); refresh(); }
  };
  return (
    <div className="space-y-4">
      <p className="text-[12.5px] text-muted">
        Semantic search finds files by meaning, not just matching words. It uses a small embedding model that runs entirely on this computer. Keyword, filename, OCR and date search work without it.
      </p>
      {!caps?.onnx_runtime && <div className="rounded-md bg-warn/10 p-3 text-[12.5px]">This build does not include the local AI runtime, so semantic search is unavailable.</div>}
      {models.map((m) => {
        const size = m.spec.files.reduce((a, f) => a + f.approx_bytes, 0);
        const p = progress[m.spec.id];
        return (
          <Card key={m.spec.id}>
            <div className="flex items-start gap-3 py-3.5">
              <Sparkles className="mt-0.5 size-4 text-accent" />
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-2 font-medium">{m.spec.name} {m.active && <Badge tone="accent">Active</Badge>} {m.installed && !m.active && <Badge>Installed</Badge>}</div>
                <div className="mt-0.5 text-[12px] text-muted">
                  {m.spec.multilingual ? "100+ languages" : "English"} · {m.spec.dim} dimensions · ~{fmtBytes(size)} · {m.spec.license} licence · version {m.spec.version}
                </div>
                {p !== undefined && <div className="mt-2 h-1 overflow-hidden rounded-full bg-line"><div className="h-full bg-accent transition-[width]" style={{ width: `${Math.round(p * 100)}%` }} /></div>}
              </div>
              <div className="flex gap-1.5">
                {!m.installed && <Button size="sm" disabled={!caps?.model_download || !isTauri || p !== undefined} onClick={() => setConfirm(m)}><Download /> Download</Button>}
                {m.installed && !m.active && <Button size="sm" onClick={() => api.activateModel(m.spec.id).then(() => { load(); refresh(); })}>Use</Button>}
                {m.installed && m.active && <Button size="sm" variant="secondary" onClick={() => api.activateModel(null).then(() => { load(); refresh(); })}>Turn off</Button>}
                {m.installed && <Button size="icon-sm" variant="ghost" aria-label="Delete model" onClick={() => api.removeModel(m.spec.id).then(() => { load(); refresh(); })}><Trash2 /></Button>}
              </div>
            </div>
          </Card>
        );
      })}
      <Dialog open={!!confirm} onOpenChange={(o) => !o && setConfirm(null)}>
        <DialogContent title="Download the model?" description="FINDLY will download the model files (about 135 MB) from Hugging Face. Only the model is downloaded; nothing about your files is sent. After this, semantic search works offline.">
          <div className="flex justify-end gap-2">
            <DialogClose asChild><Button variant="secondary">Cancel</Button></DialogClose>
            <Button onClick={() => confirm && install(confirm)}><Download /> Download</Button>
          </div>
        </DialogContent>
      </Dialog>
    </div>
  );
}

function Privacy() {
  const { caps } = useEngine();
  const storage = useStorage();
  return (
    <div className="space-y-4">
      <div className="flex items-start gap-3 rounded-lg border border-line bg-elev p-4">
        <Lock className="mt-0.5 size-5 text-ok" />
        <div className="text-[13px]">
          <div className="font-semibold">Everything stays on this device.</div>
          <p className="mt-1 text-muted">FINDLY has no account and no cloud processing. It does not upload your files, extracted text, embeddings or search history. It never moves, changes or deletes your files.</p>
        </div>
      </div>
      <Card>
        <Row title="Where your index is stored" desc={<span className="break-all font-mono text-[11.5px]">{storage?.data_dir ?? "…"}</span>}>
          <span className="text-[12px] text-muted">{storage ? fmtBytes(storage.database_bytes) : ""}</span>
        </Row>
        <Row title="File names, paths, dates, sizes" desc="Stored in the local index database (SQLite).">{<Badge tone="ok">Local</Badge>}</Row>
        <Row title="Extracted text and OCR text" desc="Stored in the local database to power keyword search and previews.">{<Badge tone="ok">Local</Badge>}</Row>
        <Row title="Embeddings (semantic vectors)" desc="Computed on this device by the local model and stored in the local database.">{<Badge tone="ok">Local</Badge>}</Row>
        <Row title="Search history and feedback" desc="Stored locally; you can turn it off or clear it under Search.">{<Badge tone="ok">Local</Badge>}</Row>
        <Row title="Network access" desc="Only when you choose to download an AI model or check for app updates. Neither request includes any information about your files.">{<Badge>On request</Badge>}</Row>
        <Row title="Telemetry" desc="This version collects no telemetry or analytics at all.">{<Badge tone="ok">None</Badge>}</Row>
        <Row title="AI-assisted search (cloud LLM)" desc="Not available in this version. If it is added, it will be off by default and ask for explicit consent before anything leaves your device.">{<Badge>Not available</Badge>}</Row>
        <Row title="OCR engine" desc={caps?.ocr ? (isAndroid ? "Google ML Kit text recognition runs on this phone." : "Tesseract runs locally.") : "Not installed."}>{<Badge tone={caps?.ocr ? "ok" : "neutral"}>{caps?.ocr ? "Local" : "Off"}</Badge>}</Row>
      </Card>
    </div>
  );
}

function Appearance() {
  const [theme, setT] = useState<Theme>(getTheme());
  const opts: { id: Theme; label: string; Icon: typeof Sun }[] = [
    { id: "system", label: "System", Icon: Monitor }, { id: "light", label: "Light", Icon: Sun }, { id: "dark", label: "Dark", Icon: Moon },
  ];
  return (
    <Card>
      <Row title="Theme">
        <div className="flex gap-1 rounded-lg border border-line bg-subtle p-0.5">
          {opts.map(({ id, label, Icon }) => (
            <button key={id} onClick={() => { setTheme(id); setT(id); }} aria-pressed={theme === id}
              className={cn("flex h-7 items-center gap-1.5 rounded-md px-2.5 text-[12.5px] text-muted cursor-default", theme === id && "bg-elev text-fg shadow-sm")}>
              <Icon className="size-3.5" /> {label}
            </button>
          ))}
        </div>
      </Row>
      <Row title="Language" desc="Interface language follows your system. More languages are coming.">
        <Badge>English</Badge>
      </Row>
    </Card>
  );
}

function Shortcuts() {
  const [cfg] = useConfig();
  const { toast } = useEngine();
  const [accel, setAccel] = useState(cfg?.global_shortcut ?? "CmdOrCtrl+Shift+F");
  return (
    <div className="space-y-4">
      <Card>
        <Row title="Global search shortcut" desc="Opens the quick search window from anywhere. Note: Ctrl+Shift+F is also “Find in files” in some editors — change it if it conflicts.">
          <div className="flex gap-2">
            <Input className="w-44 font-mono text-[12px]" value={accel} onChange={(e) => setAccel(e.target.value)} aria-label="Global shortcut" />
            <Button size="sm" variant="secondary" disabled={!isTauri} onClick={() => os.setGlobalShortcut(accel).then(() => toast("Shortcut saved.")).catch((e) => toast(String(e)))}>Save</Button>
          </div>
        </Row>
      </Card>
      <Card>
        {SHORTCUTS.filter((s) => s.id !== "focus-search-slash").map((s) => (
          <Row key={s.id} title={s.description}><Kbd keys={s.keys} /></Row>
        ))}
        <Row title="Focus search (alternative)"><Kbd keys="/" /></Row>
      </Card>
      <p className="flex items-center gap-1.5 text-[12px] text-faint"><Keyboard className="size-3.5" /> Every action in FINDLY can be done from the keyboard.</p>
    </div>
  );
}

function useStorage() {
  const [s, setS] = useState<StorageInfo | null>(null);
  const { version } = useEngine();
  useEffect(() => { api.storage().then(setS).catch(() => {}); }, [version]);
  return s;
}

function Storage() {
  const { stats, refresh, toast } = useEngine();
  const storage = useStorage();
  const [confirm, setConfirm] = useState(false);
  return (
    <div className="space-y-4">
      <Card>
        <Row title="Index database" desc={`${fmtNumber(stats?.files ?? 0)} files · ${fmtNumber(stats?.chunks ?? 0)} text sections · ${fmtNumber(stats?.embeddings ?? 0)} vectors`}>
          <span className="flex items-center gap-1.5 text-[13px]"><Database className="size-3.5 text-faint" /> {fmtBytes(storage?.database_bytes ?? 0)}</span>
        </Row>
        <Row title="AI models"><span className="text-[13px]">{fmtBytes(storage?.models_bytes ?? 0)}</span></Row>
        <Row title="Location" desc={<span className="break-all font-mono text-[11.5px]">{storage?.data_dir}</span>}><span /></Row>
      </Card>
      <Card>
        <Row title="Delete the entire index" desc="Removes all folders, extracted text, vectors, history and feedback from FINDLY. Your files are not touched.">
          <Button variant="danger" size="sm" onClick={() => setConfirm(true)}><Trash2 /> Delete index</Button>
        </Row>
      </Card>
      <Dialog open={confirm} onOpenChange={setConfirm}>
        <DialogContent title="Delete the entire index?" description="FINDLY will forget every folder and file it has indexed. Your files on disk stay exactly where they are. This cannot be undone.">
          <div className="flex justify-end gap-2">
            <DialogClose asChild><Button variant="secondary">Cancel</Button></DialogClose>
            <Button variant="danger" onClick={() => { setConfirm(false); api.deleteIndex(false).then(() => { refresh(); toast("Index deleted."); }); }}>Delete index</Button>
          </div>
        </DialogContent>
      </Dialog>
    </div>
  );
}

function About() {
  const { caps, toast } = useEngine();
  const [checking, setChecking] = useState(false);
  const [version, setVersion] = useState<string | null>(null);
  useEffect(() => { appVersion().then(setVersion).catch(() => {}); }, []);
  const check = async () => {
    setChecking(true);
    try {
      const u = await updates.check();
      if (!u) toast("FINDLY is up to date.");
      else if (isAndroid) { toast(`Version ${u.version} is available — opening the download.`); await updates.install(u); }
      else { toast(`Installing version ${u.version}… FINDLY will restart.`); await updates.install(u); }
    } catch (e) { toast(`Could not check for updates: ${String((e as Error).message ?? e)}`); } finally { setChecking(false); }
  };
  return (
    <Card>
      <Row title="FINDLY" desc={t("app.tagline")}><Badge>v{version ?? caps?.version}</Badge></Row>
      <Row title="Supported formats" desc={caps?.supported_extensions.join(", ")}><span /></Row>
      <Row title="Updates" desc={isAndroid ? "Checks GitHub for a newer version. Sends nothing about your files." : "Checks the FINDLY release server. Sends only the app version and platform."}><Button size="sm" variant="secondary" disabled={!isTauri || checking} onClick={check}>Check for updates</Button></Row>
      <Row title="Licence" desc="Apache-2.0. Third-party licences are listed in THIRD_PARTY_NOTICES."><span /></Row>
    </Card>
  );
}

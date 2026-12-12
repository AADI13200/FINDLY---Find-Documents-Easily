// Single gateway to the backend. Inside Tauri it uses IPC; in a plain browser (development)
// it talks to `findly serve` through the Vite proxy. Both reach the same Rust dispatcher.

import type {
  AppConfig, Capabilities, ChunkView, EngineEvent, Exclusion, FileRecord, Folder, HistoryEntry, IndexError,
  IndexStats, ModelStatus, Progress, SearchOptions, SearchResponse, StorageInfo,
} from "./types";

export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
/** Running on an Android phone or tablet (decides platform features, not layout). */
export const isAndroid = typeof navigator !== "undefined" && /Android/i.test(navigator.userAgent);

/** GitHub repository that publishes FINDLY releases (used for Android update checks). */
export const RELEASES_REPO = "AADI13200/FINDLY---Find-Documents-Easily";

async function invokeTauri<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(cmd, args);
}

export async function call<T>(cmd: string, args: unknown = null): Promise<T> {
  if (isTauri) return invokeTauri<T>("findly_call", { cmd, args: args ?? {} });
  const res = await fetch(`/api/${cmd}`, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(args ?? {}) });
  if (!res.ok) throw new Error(res.status === 403 ? "Dev bridge rejected the request (token mismatch)." : `Request failed (${res.status})`);
  const body = await res.json();
  if ("error" in body) throw new Error(body.error);
  return body.ok as T;
}

const tz = () => -new Date().getTimezoneOffset();

export const api = {
  search: (query: string, options: Partial<SearchOptions> = {}) =>
    call<SearchResponse>("search", { query, options: { limit: 50, filters: {}, sort: "relevance", semantic: true, record_history: false, ...options }, tz_offset_minutes: tz() }),
  addFolder: (path: string) => call<Folder>("add_folder", { path }),
  removeFolder: (id: number) => call<void>("remove_folder", { id }),
  setFolderEnabled: (id: number, value: boolean) => call<void>("set_folder_enabled", { id, value }),
  listFolders: () => call<Folder[]>("list_folders"),
  reindexFolder: (id: number, force = false) => call<void>("reindex_folder", { id, force }),
  rescanAll: () => call<void>("rescan_all"),
  pause: () => call<void>("pause"),
  resume: () => call<void>("resume"),
  cancel: () => call<void>("cancel"),
  retryFailed: () => call<number>("retry_failed"),
  progress: () => call<Progress>("progress"),
  stats: () => call<IndexStats>("stats"),
  errors: (limit = 200) => call<IndexError[]>("errors", { limit }),
  listFiles: (q: { category?: string; folder_id?: number; starred?: boolean; order?: string; limit?: number; offset?: number }) =>
    call<FileRecord[]>("list_files", q),
  getFile: (id: number) => call<FileRecord>("get_file", { id }),
  fileContent: (id: number, limit = 100) => call<ChunkView[]>("file_content", { id, limit }),
  duplicates: (id: number) => call<FileRecord[]>("duplicates", { id }),
  previewImage: (id: number) => call<{ data_url: string }>("preview_image", { id }),
  removeFile: (id: number) => call<void>("remove_file", { id }),
  setStarred: (id: number, value: boolean) => call<void>("set_starred", { id, value }),
  feedback: (file_id: number, query: string, value: 1 | -1, query_id: number | null = null) =>
    call<void>("feedback", { file_id, query, value, query_id }),
  recentSearches: (limit = 8) => call<HistoryEntry[]>("recent_searches", { limit }),
  clearHistory: () => call<void>("clear_history"),
  getConfig: () => call<AppConfig>("get_config"),
  setConfig: (cfg: AppConfig) => call<void>("set_config", cfg),
  exclusions: () => call<Exclusion[]>("list_exclusions"),
  addExclusion: (kind: Exclusion["kind"], value: string, folder_id: number | null = null) =>
    call<void>("add_exclusion", { kind, value, folder_id }),
  removeExclusion: (id: number) => call<void>("remove_exclusion", { id }),
  storage: () => call<StorageInfo>("storage"),
  deleteIndex: (include_settings: boolean) => call<void>("delete_index", { include_settings }),
  models: () => call<ModelStatus[]>("models"),
  activateModel: (id: string | null) => call<void>("activate_model", { id }),
  removeModel: (id: string) => call<void>("remove_model", { id }),
  capabilities: () => call<Capabilities>("capabilities"),
};

// ---- OS actions (only by file id; the backend resolves and authorises the path)

export const os = {
  async open(id: number) {
    if (isTauri) return invokeTauri<void>("open_file", { id });
    throw new Error("Opening files requires the desktop app.");
  },
  async reveal(id: number) {
    if (isTauri) return invokeTauri<void>("reveal_file", { id });
    throw new Error("Showing files in their folder requires the desktop app.");
  },
  async copyPath(file: FileRecord) {
    if (isTauri) {
      const { writeText } = await import("@tauri-apps/plugin-clipboard-manager");
      return writeText(file.path);
    }
    return navigator.clipboard.writeText(file.path);
  },
  async share(id: number) {
    if (isTauri) return invokeTauri<void>("share_file", { id });
    throw new Error("Sharing requires the app.");
  },
  async storageStatus(): Promise<StorageStatus> {
    if (isTauri) return invokeTauri<StorageStatus>("storage_status");
    return { granted: true, root: "", suggestions: [] };
  },
  async requestStorage() {
    if (isTauri) return invokeTauri<void>("request_storage_access");
  },
  async openExternal(url: string) {
    if (isTauri) return invokeTauri<void>("open_external", { url });
    window.open(url, "_blank", "noopener");
  },
  async pickFolders(): Promise<string[]> {
    if (isTauri && !isAndroid) {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const r = await open({ directory: true, multiple: true, title: "Choose folders for FINDLY to index" });
      if (!r) return [];
      return Array.isArray(r) ? r : [r];
    }
    const p = window.prompt("Folder to index (absolute path):");
    return p ? [p] : [];
  },
  async installModel(id: string) {
    if (isTauri) return invokeTauri<void>("install_model", { id });
    throw new Error("Model installation requires the desktop app.");
  },
  async setGlobalShortcut(accelerator: string) {
    if (isTauri) return invokeTauri<void>("set_global_shortcut", { accelerator });
  },
  async showMain(query?: string) {
    if (isTauri) return invokeTauri<void>("show_main", { query: query ?? null });
  },
  async hideQuick() {
    if (isTauri) return invokeTauri<void>("hide_quick");
  },
};

export interface StorageStatus {
  granted: boolean;
  root: string;
  suggestions: { label: string; path: string }[];
}

// ---- Updates
// Desktop: signed self-update through Rust (installs and restarts).
// Android: compare with the latest GitHub release and download the new APK in the browser.

export interface AvailableUpdate {
  version: string;
  /** Android only: where to download the APK. */
  url?: string;
}

function newer(a: string, b: string): boolean {
  const pa = a.replace(/^v/, "").split(".").map(Number);
  const pb = b.replace(/^v/, "").split(".").map(Number);
  for (let i = 0; i < 3; i++) {
    if ((pa[i] ?? 0) !== (pb[i] ?? 0)) return (pa[i] ?? 0) > (pb[i] ?? 0);
  }
  return false;
}

/** App version as released (tauri.conf.json), or null in the browser preview. */
export async function appVersion(): Promise<string | null> {
  if (!isTauri) return null;
  return (await invokeTauri<{ version: string }>("platform_info")).version;
}

export const updates = {
  async check(): Promise<AvailableUpdate | null> {
    if (!isTauri) return null;
    if (!isAndroid) return invokeTauri<AvailableUpdate | null>("check_update");
    const current = await appVersion();
    const res = await fetch(`https://api.github.com/repos/${RELEASES_REPO}/releases/latest`, { headers: { Accept: "application/vnd.github+json" } });
    if (!res.ok) return null;
    const rel = await res.json();
    const apk = (rel.assets ?? []).find((a: { name: string }) => a.name.toLowerCase().endsWith(".apk"));
    if (!apk || !current || !newer(rel.tag_name ?? "", current)) return null;
    return { version: String(rel.tag_name).replace(/^v/, ""), url: apk.browser_download_url };
  },
  async install(u: AvailableUpdate) {
    if (isAndroid && u.url) return os.openExternal(u.url);
    return invokeTauri<void>("install_update");
  },
};

// ---- Events

export async function onEngineEvent(cb: (e: EngineEvent) => void): Promise<() => void> {
  if (isTauri) {
    const { listen } = await import("@tauri-apps/api/event");
    return listen<EngineEvent>("findly://event", (e) => cb(e.payload));
  }
  // Browser dev mode: poll progress.
  let stop = false;
  let last = "";
  const tick = async () => {
    if (stop) return;
    try {
      const p = await api.progress();
      const s = JSON.stringify(p);
      if (s !== last) {
        last = s;
        cb({ type: "progress", ...p });
        cb({ type: "index_changed" });
      }
    } catch { /* bridge not running */ }
    setTimeout(tick, 1200);
  };
  tick();
  return () => { stop = true; };
}

export async function onTauriEvent<T>(name: string, cb: (payload: T) => void): Promise<() => void> {
  if (!isTauri) return () => {};
  const { listen } = await import("@tauri-apps/api/event");
  return listen<T>(name, (e) => cb(e.payload));
}

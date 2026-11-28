import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";
import { api, onEngineEvent } from "./api";
import type { AppConfig, Capabilities, Folder, IndexStats, Progress } from "./types";

interface EngineState {
  progress: Progress | null;
  folders: Folder[];
  stats: IndexStats | null;
  caps: Capabilities | null;
  config: AppConfig | null;
  /** Increments whenever the index changes; views use it to refetch. */
  version: number;
  error: string | null;
  refresh: () => Promise<void>;
  saveConfig: (c: AppConfig) => Promise<void>;
  toast: (msg: string) => void;
  toastMsg: string | null;
}

const Ctx = createContext<EngineState | null>(null);

export function EngineProvider({ children }: { children: React.ReactNode }) {
  const [progress, setProgress] = useState<Progress | null>(null);
  const [folders, setFolders] = useState<Folder[]>([]);
  const [stats, setStats] = useState<IndexStats | null>(null);
  const [caps, setCaps] = useState<Capabilities | null>(null);
  const [config, setConfig] = useState<AppConfig | null>(null);
  const [version, setVersion] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [toastMsg, setToast] = useState<string | null>(null);
  const toastTimer = useRef<number>(0);
  const pending = useRef<number>(0);

  const refresh = useCallback(async () => {
    try {
      const [f, s, c, cfg, p] = await Promise.all([api.listFolders(), api.stats(), api.capabilities(), api.getConfig(), api.progress()]);
      setFolders(f); setStats(s); setCaps(c); setConfig(cfg); setProgress(p); setError(null);
    } catch (e) {
      setError(String((e as Error).message ?? e));
    }
  }, []);

  useEffect(() => {
    refresh();
    let unlisten: (() => void) | undefined;
    onEngineEvent((e) => {
      if (e.type === "progress") {
        const { type: _t, ...p } = e;
        setProgress(p as Progress);
      }
      if (e.type === "index_changed" || e.type === "folder_updated" || e.type === "progress") {
        // Coalesce bursts of events into one refetch.
        window.clearTimeout(pending.current);
        pending.current = window.setTimeout(async () => {
          try {
            const [f, s] = await Promise.all([api.listFolders(), api.stats()]);
            setFolders(f); setStats(s); setVersion((v) => v + 1);
          } catch { /* ignore */ }
        }, e.type === "progress" ? 900 : 150);
      }
    }).then((u) => (unlisten = u));
    return () => unlisten?.();
  }, [refresh]);

  const saveConfig = useCallback(async (c: AppConfig) => {
    await api.setConfig(c);
    setConfig(c);
    setCaps(await api.capabilities());
  }, []);

  const toast = useCallback((msg: string) => {
    setToast(msg);
    window.clearTimeout(toastTimer.current);
    toastTimer.current = window.setTimeout(() => setToast(null), 2200);
  }, []);

  const value = useMemo(
    () => ({ progress, folders, stats, caps, config, version, error, refresh, saveConfig, toast, toastMsg }),
    [progress, folders, stats, caps, config, version, error, refresh, saveConfig, toast, toastMsg],
  );
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

export function useEngine() {
  const v = useContext(Ctx);
  if (!v) throw new Error("useEngine outside EngineProvider");
  return v;
}

export function useDebounced<T>(value: T, ms: number): T {
  const [v, setV] = useState(value);
  useEffect(() => {
    const id = window.setTimeout(() => setV(value), ms);
    return () => window.clearTimeout(id);
  }, [value, ms]);
  return v;
}

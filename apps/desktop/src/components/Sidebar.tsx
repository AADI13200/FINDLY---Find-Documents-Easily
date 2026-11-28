import { Clock, FileSpreadsheet, FileText, FolderSearch, Image, Layers, Presentation, Search, Settings, Star, FileCode2 } from "lucide-react";
import { useEffect, useState } from "react";
import { api } from "@/lib/api";
import { fmtNumber, t } from "@/lib/i18n";
import { useEngine } from "@/lib/store";
import type { HistoryEntry } from "@/lib/types";
import { cn } from "@/lib/utils";
import { Logo } from "./Logo";
import { StatusPill } from "./StatusPill";

export type View =
  | { name: "home" }
  | { name: "files"; category?: string; starred?: boolean }
  | { name: "indexing" }
  | { name: "settings"; tab?: string };

function Item({ active, icon: Icon, label, count, onClick }: { active?: boolean; icon: typeof Search; label: string; count?: number; onClick: () => void }) {
  return (
    <button
      onClick={onClick}
      className={cn(
        "group flex h-7 w-full items-center gap-2 rounded-md px-2 text-[13px] text-muted hover:bg-hover hover:text-fg cursor-default",
        active && "bg-active text-fg",
      )}
    >
      <Icon className="size-[15px] shrink-0" strokeWidth={1.8} />
      <span className="truncate">{label}</span>
      {count !== undefined && <span className="ml-auto text-[11.5px] tabular-nums text-faint">{fmtNumber(count)}</span>}
    </button>
  );
}

const CATS: { id: string; icon: typeof Search }[] = [
  { id: "document", icon: FileText },
  { id: "spreadsheet", icon: FileSpreadsheet },
  { id: "presentation", icon: Presentation },
  { id: "image", icon: Image },
  { id: "code", icon: FileCode2 },
];

export function Sidebar({ view, setView, inSearch, onSearchHistory }: { view: View; setView: (v: View) => void; inSearch: boolean; onSearchHistory: (q: string) => void }) {
  const { stats, version } = useEngine();
  const [recent, setRecent] = useState<HistoryEntry[]>([]);
  useEffect(() => {
    api.recentSearches(6).then(setRecent).catch(() => {});
  }, [version, inSearch]);
  const count = (c: string) => stats?.by_category.find(([k]) => k === c)?.[1] ?? 0;

  return (
    <aside className="flex w-[228px] shrink-0 flex-col border-r border-line bg-subtle/60">
      <div className="flex h-12 items-center px-4" data-tauri-drag-region>
        <Logo />
      </div>
      <nav className="flex-1 space-y-4 overflow-y-auto px-2 pb-3">
        <div className="space-y-px">
          <Item icon={Search} label={t("nav.search")} active={view.name === "home"} onClick={() => setView({ name: "home" })} />
          <Item icon={Star} label={t("nav.starred")} active={view.name === "files" && !!view.starred} onClick={() => setView({ name: "files", starred: true })} />
          <Item icon={Layers} label={t("nav.all")} count={stats?.files} active={view.name === "files" && !view.category && !view.starred} onClick={() => setView({ name: "files" })} />
        </div>
        <div>
          <div className="px-2 pb-1 text-[11px] font-medium uppercase tracking-wider text-faint">{t("nav.categories")}</div>
          <div className="space-y-px">
            {CATS.map((c) => (
              <Item key={c.id} icon={c.icon} label={t(`cat.${c.id}`)} count={count(c.id)} active={view.name === "files" && view.category === c.id} onClick={() => setView({ name: "files", category: c.id })} />
            ))}
          </div>
        </div>
        {recent.length > 0 && (
          <div>
            <div className="px-2 pb-1 text-[11px] font-medium uppercase tracking-wider text-faint">{t("nav.recent")}</div>
            <div className="space-y-px">
              {recent.map((r) => (
                <Item key={r.id} icon={Clock} label={r.query} onClick={() => onSearchHistory(r.query)} />
              ))}
            </div>
          </div>
        )}
      </nav>
      <div className="space-y-px border-t border-line p-2">
        <Item icon={FolderSearch} label={t("nav.indexing")} active={view.name === "indexing"} onClick={() => setView({ name: "indexing" })} />
        <Item icon={Settings} label={t("nav.settings")} active={view.name === "settings"} onClick={() => setView({ name: "settings" })} />
        <StatusPill onClick={() => setView({ name: "indexing" })} />
      </div>
    </aside>
  );
}

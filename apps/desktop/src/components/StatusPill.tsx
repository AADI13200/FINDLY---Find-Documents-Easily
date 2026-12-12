import { CheckCircle2, Loader2, PauseCircle } from "lucide-react";
import { fmtNumber, t } from "@/lib/i18n";
import { useEngine } from "@/lib/store";

export function StatusPill({ onClick }: { onClick?: () => void }) {
  const { progress, stats } = useEngine();
  const state = progress?.state ?? "idle";
  const busy = state === "scanning" || state === "indexing" || state === "embedding";
  const total = stats?.files ?? 0;
  const done = stats?.indexed ?? 0;
  const pct = total > 0 ? Math.min(100, Math.round((done / total) * 100)) : 0;
  return (
    <button onClick={onClick} className="mt-1 w-full rounded-md px-2 py-2 text-left hover:bg-hover cursor-default" aria-live="polite">
      <div className="flex items-center gap-2 text-[12px]">
        {state === "paused" ? (
          <PauseCircle className="size-3.5 text-warn" />
        ) : busy ? (
          <Loader2 className="size-3.5 animate-spin text-accent" />
        ) : (
          <CheckCircle2 className="size-3.5 text-ok" />
        )}
        <span className="text-fg">{t(`status.${state}`)}</span>
        {busy && <span className="ml-auto tabular-nums text-faint">{pct}%</span>}
      </div>
      {busy && (
        <>
          <div className="mt-1.5 h-1 overflow-hidden rounded-full bg-line">
            <div className="h-full rounded-full bg-accent transition-[width] duration-500" style={{ width: `${pct}%` }} />
          </div>
          <div className="mt-1 truncate text-[11px] text-faint">
            {state === "scanning" ? `${fmtNumber(progress?.scanned ?? 0)} found` : t("status.pending", { n: fmtNumber(progress?.pending ?? 0) })}
          </div>
        </>
      )}
      {!busy && total > 0 && <div className="mt-0.5 text-[11px] text-faint">{fmtNumber(total)} files</div>}
    </button>
  );
}

/** Compact indexing indicator for the phone header. */
export function StatusDot({ onClick }: { onClick?: () => void }) {
  const { progress, stats } = useEngine();
  const state = progress?.state ?? "idle";
  const busy = state === "scanning" || state === "indexing" || state === "embedding";
  const total = stats?.files ?? 0;
  const pct = total > 0 ? Math.min(100, Math.round(((stats?.indexed ?? 0) / total) * 100)) : 0;
  return (
    <button onClick={onClick} className="flex items-center gap-1.5 rounded-full px-2 py-1 text-[12px] text-muted hover:bg-hover" aria-label={t(`status.${state}`)}>
      {state === "paused" ? <PauseCircle className="size-4 text-warn" /> : busy ? <Loader2 className="size-4 animate-spin text-accent" /> : <CheckCircle2 className="size-4 text-ok" />}
      {busy && <span className="tabular-nums">{pct}%</span>}
    </button>
  );
}

import { displayKeys } from "@/lib/shortcuts";
import { cn } from "@/lib/utils";

export function Kbd({ keys, className }: { keys: string; className?: string }) {
  return (
    <span className={cn("inline-flex items-center gap-0.5", className)}>
      {displayKeys(keys).map((k, i) => (
        <kbd key={i} className="min-w-[18px] h-[18px] px-1 inline-flex items-center justify-center rounded-[4px] border border-line bg-subtle text-[10.5px] font-medium text-muted font-sans">
          {k}
        </kbd>
      ))}
    </span>
  );
}

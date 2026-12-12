import { Search, X } from "lucide-react";
import { forwardRef } from "react";
import { t } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { Kbd } from "./ui/kbd";
import { isAndroid } from "@/lib/api";

export const SearchBar = forwardRef<HTMLInputElement, { value: string; onChange: (v: string) => void; large?: boolean; autoFocus?: boolean }>(
  ({ value, onChange, large, autoFocus }, ref) => (
    <div className={cn(
      "group relative flex items-center rounded-xl border border-line bg-elev transition-shadow focus-within:border-accent focus-within:ring-4 focus-within:ring-[var(--ring)]/30",
      large ? "h-14 px-4 shadow-panel" : "h-10 px-3",
    )}>
      <Search className={cn("shrink-0 text-faint", large ? "size-5" : "size-4")} strokeWidth={2} />
      <input
        ref={ref}
        data-search-input="true"
        value={value}
        autoFocus={autoFocus}
        onChange={(e) => onChange(e.target.value)}
        placeholder={t("search.placeholder")}
        aria-label={t("search.placeholder")}
        spellCheck={false}
        autoComplete="off"
        enterKeyHint="search"
        maxLength={500}
        className={cn("h-full min-w-0 flex-1 bg-transparent outline-none placeholder:text-faint", large ? "px-3 text-[16px]" : "px-2.5 text-[14px]")}
      />
      {value ? (
        <button onClick={() => onChange("")} className="rounded-md p-1 text-faint hover:bg-hover hover:text-fg" aria-label="Clear search"><X className="size-4" /></button>
      ) : isAndroid ? null : (
        <Kbd keys="Mod+K" />
      )}
    </div>
  ),
);
SearchBar.displayName = "SearchBar";

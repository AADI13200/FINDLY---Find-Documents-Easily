import { ChevronDown } from "lucide-react";
import { cn } from "@/lib/utils";

export function Select({ className, children, ...props }: React.SelectHTMLAttributes<HTMLSelectElement>) {
  return (
    <span className={cn("relative inline-flex", className)}>
      <select
        className="h-7 appearance-none rounded-md border border-line bg-elev pl-2.5 pr-7 text-[12.5px] text-fg outline-none hover:bg-hover focus:ring-2 focus:ring-[var(--ring)]"
        {...props}
      >
        {children}
      </select>
      <ChevronDown className="pointer-events-none absolute right-2 top-1/2 size-3.5 -translate-y-1/2 text-faint" />
    </span>
  );
}

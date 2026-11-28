import * as React from "react";
import { cn } from "@/lib/utils";

export const Input = React.forwardRef<HTMLInputElement, React.InputHTMLAttributes<HTMLInputElement>>(({ className, ...props }, ref) => (
  <input
    ref={ref}
    className={cn(
      "h-8 w-full rounded-md border border-line bg-elev px-2.5 text-[13px] text-fg placeholder:text-faint outline-none focus:border-accent focus:ring-2 focus:ring-[var(--ring)]",
      className,
    )}
    {...props}
  />
));
Input.displayName = "Input";

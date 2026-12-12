import { ArrowLeft } from "lucide-react";
import { useEffect, useRef } from "react";

/**
 * Desktop: fixed-width panel beside the list.
 * Phone: full-screen page over the list; the Android back button (or the arrow) closes it.
 */
export function PreviewPane({ compact, open, onClose, title, children }: {
  compact: boolean;
  open: boolean;
  onClose: () => void;
  title: string;
  children: React.ReactNode;
}) {
  const closedByBack = useRef(false);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  useEffect(() => {
    if (!compact || !open) return;
    closedByBack.current = false;
    history.pushState({ findlyPreview: true }, "");
    const onPop = () => {
      closedByBack.current = true;
      onCloseRef.current();
    };
    window.addEventListener("popstate", onPop);
    return () => {
      window.removeEventListener("popstate", onPop);
      // Closed with the arrow instead of the back button: drop the history entry we added.
      if (!closedByBack.current && history.state?.findlyPreview) history.back();
    };
  }, [compact, open]);

  if (!open) return null;
  if (!compact) return <div className="w-[392px] shrink-0 border-l border-line bg-elev">{children}</div>;
  return (
    <div className="fixed inset-0 z-30 flex flex-col bg-elev pt-[env(safe-area-inset-top)] animate-in">
      <div className="flex h-12 shrink-0 items-center gap-1 border-b border-line px-1">
        <button onClick={onClose} className="rounded-md p-2.5 text-muted hover:bg-hover" aria-label="Back"><ArrowLeft className="size-5" /></button>
        <span className="truncate text-[14px] font-medium">{title}</span>
      </div>
      <div className="min-h-0 flex-1">{children}</div>
    </div>
  );
}

import { useEffect, useState } from "react";
import { isAndroid } from "./api";

const QUERY = "(max-width: 760px)";

/** Phone layout: always on Android, or when the window is narrow. */
export function useCompact(): boolean {
  const get = () => isAndroid || (typeof window !== "undefined" && window.matchMedia(QUERY).matches);
  const [compact, setCompact] = useState(get);
  useEffect(() => {
    const m = window.matchMedia(QUERY);
    const on = () => setCompact(get());
    m.addEventListener("change", on);
    return () => m.removeEventListener("change", on);
  }, []);
  return compact;
}

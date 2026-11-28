// Extensible in-app shortcut registry. Global (system-wide) shortcuts are handled by the
// Rust side; these only fire while a FINDLY window has focus.
import { useEffect } from "react";

export interface ShortcutDef {
  id: string;
  keys: string; // e.g. "Mod+K", "Escape", "Mod+Enter", "/"
  description: string;
  /** Fire even when focus is in a text field. */
  allowInInput?: boolean;
}

export const SHORTCUTS: ShortcutDef[] = [
  { id: "focus-search", keys: "Mod+K", description: "Focus search", allowInInput: true },
  { id: "focus-search-slash", keys: "/", description: "Focus search" },
  { id: "next", keys: "ArrowDown", description: "Next result", allowInInput: true },
  { id: "prev", keys: "ArrowUp", description: "Previous result", allowInInput: true },
  { id: "open", keys: "Enter", description: "Open selected file", allowInInput: true },
  { id: "reveal", keys: "Mod+Enter", description: "Show selected file in folder", allowInInput: true },
  { id: "copy-path", keys: "Mod+Shift+C", description: "Copy path of selected file", allowInInput: true },
  { id: "star", keys: "Mod+D", description: "Star / unstar selected file", allowInInput: true },
  { id: "escape", keys: "Escape", description: "Clear search or close panel", allowInInput: true },
  { id: "settings", keys: "Mod+,", description: "Open settings", allowInInput: true },
];

export const isMac = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform);

export function displayKeys(keys: string): string[] {
  return keys.split("+").map((k) =>
    k === "Mod" ? (isMac ? "⌘" : "Ctrl") : k === "Shift" ? (isMac ? "⇧" : "Shift") : k === "ArrowDown" ? "↓" : k === "ArrowUp" ? "↑" : k === "Enter" ? "↵" : k === "Escape" ? "Esc" : k,
  );
}

function matches(e: KeyboardEvent, keys: string): boolean {
  const parts = keys.split("+");
  const key = parts[parts.length - 1];
  const mod = parts.includes("Mod");
  const shift = parts.includes("Shift");
  const modPressed = isMac ? e.metaKey : e.ctrlKey;
  if (mod !== modPressed) return false;
  if (shift !== e.shiftKey && key.length > 1) return false;
  if (e.altKey) return false;
  return e.key.toLowerCase() === key.toLowerCase();
}

export function useShortcuts(handlers: Partial<Record<string, (e: KeyboardEvent) => void>>, deps: unknown[] = []) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const inInput = !!target && (target.tagName === "INPUT" || target.tagName === "TEXTAREA" || target.isContentEditable);
      for (const def of SHORTCUTS) {
        const h = handlers[def.id];
        if (!h || !matches(e, def.keys)) continue;
        if (inInput && !def.allowInInput) continue;
        if (inInput && def.id === "open" && target?.dataset.searchInput !== "true") continue;
        e.preventDefault();
        h(e);
        return;
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, deps);
}

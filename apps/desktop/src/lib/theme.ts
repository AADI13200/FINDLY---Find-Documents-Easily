export type Theme = "system" | "light" | "dark";

const media = typeof window !== "undefined" ? window.matchMedia("(prefers-color-scheme: dark)") : null;
let current: Theme = (localStorage.getItem("findly.theme") as Theme) || "system";

function apply() {
  const dark = current === "dark" || (current === "system" && !!media?.matches);
  document.documentElement.classList.toggle("dark", dark);
}

export function initTheme() {
  apply();
  media?.addEventListener("change", apply);
  // Keep the main and quick-search windows in sync.
  window.addEventListener("storage", (e) => {
    if (e.key === "findly.theme") {
      current = (e.newValue as Theme) || "system";
      apply();
    }
  });
}

export function setTheme(t: Theme) {
  current = t;
  try { localStorage.setItem("findly.theme", t); } catch { /* storage unavailable */ }
  apply();
}

export function getTheme(): Theme {
  return current;
}

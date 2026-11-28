// Minimal, dependency-free i18n. Add a locale by dropping `src/locales/<lang>.json` with the
// same keys; missing keys fall back to English. Dates, numbers and sizes use Intl.
import en from "@/locales/en.json";

type Dict = Record<string, string>;
const bundles = import.meta.glob<{ default: Dict }>("../locales/*.json", { eager: true });
const dicts: Record<string, Dict> = {};
for (const [path, mod] of Object.entries(bundles)) {
  const lang = path.split("/").pop()!.replace(".json", "");
  dicts[lang] = mod.default;
}

let locale = (typeof navigator !== "undefined" ? navigator.language : "en") || "en";

export function setLocale(l: string | null) {
  locale = l || navigator.language || "en";
  document.documentElement.lang = locale;
}
export function getLocale() {
  return locale;
}

export function t(key: string, params: Record<string, string | number> = {}): string {
  const base = locale.split("-")[0];
  const s = dicts[locale]?.[key] ?? dicts[base]?.[key] ?? (en as Dict)[key] ?? key;
  return s.replace(/\{(\w+)\}/g, (_, k) => String(params[k] ?? `{${k}}`));
}

export function fmtBytes(n: number): string {
  if (!Number.isFinite(n)) return "–";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  let v = n;
  while (v >= 1024 && i < units.length - 1) { v /= 1024; i++; }
  return `${new Intl.NumberFormat(locale, { maximumFractionDigits: v < 10 && i > 0 ? 1 : 0 }).format(v)} ${units[i]}`;
}

export function fmtNumber(n: number): string {
  return new Intl.NumberFormat(locale).format(n);
}

/** "3 days ago" for recent dates, otherwise a localized date. */
export function fmtDate(unix: number | null | undefined): string {
  if (!unix) return "–";
  const d = new Date(unix * 1000);
  const diff = (Date.now() - d.getTime()) / 1000;
  const rtf = new Intl.RelativeTimeFormat(locale, { numeric: "auto" });
  if (diff < 60) return rtf.format(0, "second");
  if (diff < 3600) return rtf.format(-Math.round(diff / 60), "minute");
  if (diff < 86400) return rtf.format(-Math.round(diff / 3600), "hour");
  if (diff < 7 * 86400) return rtf.format(-Math.round(diff / 86400), "day");
  return new Intl.DateTimeFormat(locale, { year: "numeric", month: "short", day: "numeric" }).format(d);
}

export function fmtDateTime(unix: number | null | undefined): string {
  if (!unix) return "–";
  return new Intl.DateTimeFormat(locale, { dateStyle: "medium", timeStyle: "short" }).format(new Date(unix * 1000));
}

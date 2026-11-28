import { FileArchive, FileAudio, FileCode2, FileImage, FileJson2, FileSpreadsheet, FileText, FileVideo, File, Presentation } from "lucide-react";
import { cn } from "@/lib/utils";

const MAP: Record<string, { Icon: typeof File; tint: string }> = {
  pdf: { Icon: FileText, tint: "text-[oklch(0.6_0.19_25)] bg-[oklch(0.6_0.19_25/0.1)]" },
  document: { Icon: FileText, tint: "text-[oklch(0.58_0.15_250)] bg-[oklch(0.58_0.15_250/0.1)]" },
  spreadsheet: { Icon: FileSpreadsheet, tint: "text-[oklch(0.58_0.14_155)] bg-[oklch(0.58_0.14_155/0.1)]" },
  presentation: { Icon: Presentation, tint: "text-[oklch(0.65_0.16_55)] bg-[oklch(0.65_0.16_55/0.12)]" },
  image: { Icon: FileImage, tint: "text-[oklch(0.6_0.16_320)] bg-[oklch(0.6_0.16_320/0.1)]" },
  code: { Icon: FileCode2, tint: "text-[oklch(0.6_0.12_200)] bg-[oklch(0.6_0.12_200/0.1)]" },
  data: { Icon: FileJson2, tint: "text-[oklch(0.6_0.12_200)] bg-[oklch(0.6_0.12_200/0.1)]" },
  archive: { Icon: FileArchive, tint: "text-muted bg-subtle" },
  audio: { Icon: FileAudio, tint: "text-muted bg-subtle" },
  video: { Icon: FileVideo, tint: "text-muted bg-subtle" },
  other: { Icon: File, tint: "text-muted bg-subtle" },
};

export function FileIcon({ category, extension, size = "md" }: { category: string; extension: string; size?: "sm" | "md" | "lg" }) {
  const entry = (extension === "pdf" ? MAP.pdf : MAP[category]) ?? MAP.other;
  const { Icon, tint } = entry;
  const box = size === "lg" ? "size-11 rounded-lg [&_svg]:size-5" : size === "sm" ? "size-6 rounded-md [&_svg]:size-3.5" : "size-8 rounded-md [&_svg]:size-4";
  return (
    <span className={cn("relative inline-flex shrink-0 items-center justify-center", box, tint)} aria-hidden>
      <Icon strokeWidth={1.8} />
    </span>
  );
}

export function categoryLabel(cat: string, ext: string): string {
  if (ext) return ext.toUpperCase();
  return cat;
}

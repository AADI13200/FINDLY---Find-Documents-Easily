export function LogoMark({ size = 22 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 32 32" aria-hidden>
      <rect x="1" y="1" width="30" height="30" rx="8" fill="var(--text)" />
      <circle cx="14.5" cy="14" r="6.6" fill="none" stroke="var(--accent)" strokeWidth="2.4" />
      <path d="M19.4 19 L24 23.6" stroke="var(--accent)" strokeWidth="2.8" strokeLinecap="round" />
      <path d="M14.5 10.4 L15.4 13.1 L18.1 14 L15.4 14.9 L14.5 17.6 L13.6 14.9 L10.9 14 L13.6 13.1 Z" fill="var(--bg)" />
    </svg>
  );
}

export function Logo() {
  return (
    <div className="flex items-center gap-2">
      <LogoMark />
      <span className="text-[14px] font-semibold tracking-[0.06em]">FINDLY</span>
    </div>
  );
}

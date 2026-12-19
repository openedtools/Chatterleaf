
// Terracotta hills along the bottom while recording (plan PL6). Home's paper scene is in HomePaper.
// Decorative only, drawn from the colour tokens so both themes follow.

// See-through, for the hills that lie over the live transcript
const tint = (token: string, alpha: number) => ({ fill: `rgb(var(--${token}) / ${alpha})` });

/** Terracotta hills along the bottom edge, with a small sun above the right-hand hill. */
export function RecordingHills({ className = '', style }: { className?: string; style?: React.CSSProperties }) {
  return (
    <svg
      style={style}
      aria-hidden="true"
      focusable="false"
      viewBox="0 0 1200 220"
      preserveAspectRatio="xMidYMax slice"
      className={`pointer-events-none select-none ${className}`}
    >
      <circle cx="930" cy="84" r="22" style={tint('accent', 0.75)} />
      <path d="M0 120 C220 40 420 150 640 96 C820 52 1000 70 1200 40 V220 H0 Z" style={tint('accent', 0.14)} />
      <path d="M0 160 C260 100 470 190 720 140 C900 104 1060 120 1200 96 V220 H0 Z" style={tint('accent', 0.22)} />
      <path d="M0 196 C300 160 560 214 820 184 C980 166 1100 176 1200 164 V220 H0 Z" style={tint('accent', 0.32)} />
    </svg>
  );
}

import { HILLS } from '@/lib/drawings.generated';
import { Sprig } from './Drawn';

// The landscapes the iPhone app has too, drawn for a window (plan PL6, PY3): paper hills with a low
// sun across the top of Home, terracotta hills along the bottom while recording. Decorative only, drawn from
// the colour tokens so both themes follow.

// Solid mixes with the page colour, so a hill in front hides what is behind it
const fill = (token: string, share: number) => ({ fill: `color-mix(in srgb, rgb(var(--${token})) ${Math.round(share * 100)}%, rgb(var(--paper)))` });
// See-through, for the hills that lie over the live transcript
const tint = (token: string, alpha: number) => ({ fill: `rgb(var(--${token}) / ${alpha})` });

/**
 * Paper hills under a low sun, across the top of Home, with two sprigs that sway (plan PY3). The
 * front hill is the page itself.
 */
export function HomeHills({ className = '', style }: { className?: string; style?: React.CSSProperties }) {
  const hill = (d: string, fillStyle: React.CSSProperties) => (
    <svg viewBox="0 0 640 180" preserveAspectRatio="none" focusable="false" className="absolute inset-0 h-full w-full"><path d={d} style={fillStyle} /></svg>
  );
  return (
    <div data-home-hills aria-hidden="true" style={style} className={`pointer-events-none select-none overflow-hidden bg-accent-tint ${className}`}>
      <span className="absolute rounded-full bg-accent/75" style={{ left: '72%', top: '20%', width: 36, height: 36 }} />
      {hill(HILLS[0], fill('sage', 0.3))}
      {hill(HILLS[1], fill('sage', 0.55))}
      <Sprig height={74} className="absolute" style={{ left: '9%', bottom: '12%' }} />
      <Sprig height={48} token="--sage" className="absolute" style={{ left: 'calc(9% + 44px)', bottom: '12%', animationDelay: '-3s' }} />
      {hill(HILLS[2], { fill: 'rgb(var(--paper))' })}
    </div>
  );
}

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

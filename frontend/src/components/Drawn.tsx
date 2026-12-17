'use client';

// The drawn look (plan PY1 to PY4): a leaf for every meeting, a folder's colour, a sprig. The
// shapes come from scripts/brand-mark.mjs and the iPhone app draws the same ones. All of it is
// decoration: screen readers skip it, and it stays still when the person asks for less motion.

import { useId, type CSSProperties } from 'react';
import { LEAF } from '@/lib/mark.generated';
import { SPRIG_LEAVES, SPRIG_STEM } from '@/lib/drawings.generated';
import { leafVein, scaled } from '@/lib/leaf';

const colour = (token: string) => `rgb(var(${token}))`;

/** A meeting's own leaf. `said` is how much was said in each sixth of it; none gives a plain vein. */
export function MeetingLeaf({ said, token, size = 22, className = '' }: { said?: number[]; token: string; size?: number; className?: string }) {
  // url(#...) does not take the colons React puts in its ids
  const id = `leaf${useId().replace(/[^a-zA-Z0-9]/g, '')}`;
  return (
    <svg data-leaf={token} aria-hidden="true" focusable="false" width={size} height={size} viewBox="28 22 456 456" className={`flex-shrink-0 ${className}`}>
      <mask id={id} maskUnits="userSpaceOnUse" x="0" y="0" width="512" height="512">
        <rect width="512" height="512" fill="white" />
        <path d={leafVein(said ? scaled(said) : null)} fill="none" stroke="black" strokeWidth="30" strokeLinecap="round" strokeLinejoin="round" />
      </mask>
      <path d={LEAF} style={{ fill: colour(token) }} mask={`url(#${id})`} />
    </svg>
  );
}

/** Someone's initial on their folder's colour. */
export function PersonDot({ name, token, size = 30 }: { name: string; token: string; size?: number }) {
  return (
    <span
      aria-hidden="true"
      className="inline-flex flex-shrink-0 items-center justify-center rounded-full font-semibold text-paper"
      style={{ width: size, height: size, fontSize: size * 0.42, backgroundColor: colour(token) }}
    >
      {initial(name)}
    </span>
  );
}

/** The first letter as a person sees it: an accent or an emoji stays in one piece. */
export const initial = (name: string) => (Array.from(name.trim().normalize('NFC'))[0] ?? '').toUpperCase();

/** A sprig in ink, its colour printed a little off the line, as on an old plate. It sways. */
export function Sprig({ height = 72, token = '--accent', still = false, className = '', style }: { height?: number; token?: string; still?: boolean; className?: string; style?: CSSProperties }) {
  const ink = { fill: 'none', stroke: 'rgb(var(--ink) / 0.75)', strokeWidth: 1.6, strokeLinecap: 'round' as const, strokeLinejoin: 'round' as const };
  return (
    <svg
      data-sprig
      aria-hidden="true"
      focusable="false"
      viewBox="-1 -2 84 122"
      width={(height * 84) / 122}
      height={height}
      className={`pointer-events-none select-none ${still ? '' : 'sprig-sway'} ${className}`}
      style={style}
    >
      <g transform="translate(2.5 2)">
        {SPRIG_LEAVES.map((d) => <path key={d} d={d} style={{ fill: `rgb(var(${token}) / 0.45)` }} />)}
      </g>
      <path d={SPRIG_STEM} style={ink} />
      {SPRIG_LEAVES.map((d) => <path key={d} d={d} style={ink} />)}
    </svg>
  );
}

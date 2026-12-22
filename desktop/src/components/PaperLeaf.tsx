'use client';

// The leaf cut from coloured paper (owner, 2026-12-20, matching the iPhone): a torn rim where the
// paper's pale core shows through unevenly, pale fibres and dark flecks in the colour, a tone
// that is lighter at the top right and deeper at the foot, fine grain and a soft shadow. Drawn in
// the mark's 456 unit frame, inside an <svg> or a transformed <g>; everything is still, made once.

import { memo, useId } from 'react';
import { fibres, tornLeafPath } from '@/lib/tornLeaf';

/** The pale core, which shows where coloured paper tears; the same in light and dark */
const CORE = 'rgb(var(--leaf-core) / 0.92)';
/** Light on the paper's raised side and its fibres, and shade at its foot and in its flecks */
const GLINT = 'rgb(var(--glint))';
const SHADE = 'rgb(var(--shadow))';

const tiles = new Map<number, ReturnType<typeof fibres>>();
function tileOf(size: number) {
  if (!tiles.has(size)) tiles.set(size, fibres(size));
  return tiles.get(size)!;
}

/** The torn outline, for a clip that keeps a line inside the leaf */
export function tornLeafClip(size: number, seed = 0) {
  return tornLeafPath(seed, size < 60 ? 2.5 : 4);
}

/**
 * The leaf as torn paper, without its vein. `size` is how wide it shows on screen, in pixels, so
 * the tear and the fibres keep their size on small leaves.
 */
export const PaperLeaf = memo(function PaperLeaf({ size, seed = 0, colour = 'rgb(var(--accent))', transform }: { size: number; seed?: number; colour?: string; transform?: string }) {
  const id = useId().replace(/:/g, '');
  const small = size < 60;
  const leaf = tornLeafPath(seed, small ? 2.5 : 4);
  const core = tornLeafPath(seed + 5.3, small ? 3 : 6, small ? 4 : 7);
  // A tile 160 screen pixels wide, in the mark's units
  const tile = Math.round((160 * 456) / Math.max(size, 1));
  const { light, dark } = tileOf(tile);
  const unit = 456 / Math.max(size, 1);
  return (
    <g transform={transform} style={{ filter: `drop-shadow(1.5px ${small ? 1.5 : 3}px ${small ? 1.5 : 3}px rgb(var(--shadow) / 0.3))` }}>
      <defs>
        <clipPath id={`${id}-clip`}>
          <path d={leaf} />
        </clipPath>
        <linearGradient id={`${id}-tone`} x1="1" y1="0" x2="0" y2="1">
          <stop offset="0" style={{ stopColor: GLINT }} stopOpacity="0.16" />
          <stop offset="0.5" style={{ stopColor: GLINT }} stopOpacity="0" />
          <stop offset="1" style={{ stopColor: SHADE }} stopOpacity="0.12" />
        </linearGradient>
        <pattern id={`${id}-fibres`} patternUnits="userSpaceOnUse" width={tile} height={tile}>
          <path d={light.join('')} fill="none" style={{ stroke: GLINT }} strokeOpacity="0.09" strokeWidth={0.8 * unit} strokeLinecap="round" />
          <path d={dark.join('')} style={{ fill: SHADE }} fillOpacity="0.12" />
        </pattern>
        <filter id={`${id}-grain`} x="0" y="0" width="100%" height="100%">
          <feTurbulence type="fractalNoise" baseFrequency={(0.9 / unit).toFixed(4)} numOctaves="2" seed="7" />
          <feColorMatrix values="0 0 0 0 0  0 0 0 0 0  0 0 0 0 0  0 0 0 0.09 0" />
        </filter>
      </defs>
      <path d={core} style={{ fill: CORE }} />
      <path d={leaf} style={{ fill: colour }} />
      <g clipPath={`url(#${id}-clip)`}>
        <rect x="28" y="22" width="456" height="456" fill={`url(#${id}-tone)`} />
        <rect x="28" y="22" width="456" height="456" fill={`url(#${id}-fibres)`} opacity={small ? 0.6 : 1} />
        <rect x="28" y="22" width="456" height="456" filter={`url(#${id}-grain)`} />
      </g>
    </g>
  );
});

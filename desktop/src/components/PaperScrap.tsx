'use client';

// A still scrap of torn paper for pages with nothing on them yet (parity, Look): a cream sheet
// with a peach slip tucked behind it and a small leaf laid on top. It never moves and says
// nothing to a screen reader; the words under it do.

import { useMemo } from 'react';
import { hash } from './Paper';
import { PaperLeaf } from './PaperLeaf';

const W = 220;
const H = 120;

/** A four-sided piece of paper torn along every edge */
function torn(x: number, y: number, w: number, h: number, seed: number): string {
  const points: string[] = [];
  const side = (fromX: number, fromY: number, toX: number, toY: number, n: number) => {
    const length = Math.hypot(toX - fromX, toY - fromY);
    const steps = Math.round(length / 3);
    for (let i = 0; i < steps; i += 1) {
      const t = i / steps;
      const off = (hash(i * 0.61 + seed * 3.7 + n * 9.1) - 0.5) * 2.4 + Math.sin(i / 7 + seed + n) * 1.3;
      // Off the line, at a right angle to it
      points.push(`${(fromX + (toX - fromX) * t + ((toY - fromY) / length) * off).toFixed(1)},${(fromY + (toY - fromY) * t - ((toX - fromX) / length) * off).toFixed(1)}`);
    }
  };
  side(x, y, x + w, y + 3, 1);
  side(x + w, y + 3, x + w - 4, y + h, 2);
  side(x + w - 4, y + h, x + 3, y + h - 2, 3);
  side(x + 3, y + h - 2, x, y, 4);
  return `M${points.join('L')}Z`;
}

export function PaperScrap({ width = 170, seed = 1 }: { width?: number; seed?: number }) {
  const [slip, sheet] = useMemo(() => [torn(58, 18, 132, 74, seed + 4), torn(28, 26, 140, 78, seed)], [seed]);
  const shadow = { filter: 'drop-shadow(0 1.5px 2.5px rgb(var(--shadow) / 0.2))' };
  return (
    <svg className="paper-scrap" data-paper-scrap viewBox={`0 0 ${W} ${H}`} width={width} height={(width * H) / W} aria-hidden="true" focusable="false">
      <g transform={`rotate(5 ${W / 2} ${H / 2})`} style={shadow}>
        <path d={slip} style={{ fill: 'rgb(var(--peach))' }} />
      </g>
      <g transform={`rotate(-3 ${W / 2} ${H / 2})`} style={shadow}>
        <path d={sheet} style={{ fill: 'rgb(var(--surface-hover))' }} />
        {/* Two faint ruled lines, nothing written on them */}
        <path d="M46 52h74M46 66h52" fill="none" style={{ stroke: 'rgb(var(--line-strong) / 0.35)' }} strokeWidth="1" />
      </g>
      <PaperLeaf size={34} seed={seed} colour="rgb(var(--sage-leaf))" transform="translate(130 50) scale(0.1)" />
    </svg>
  );
}

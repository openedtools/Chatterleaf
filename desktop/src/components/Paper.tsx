'use client';

// The paper pieces, as on the iPhone and iPad: torn sheets and slips, the corner of torn paper at
// the window's top right, the sidebar's torn edge, and Home's scene of torn layers under a low
// paper sun with the leaf. Home's scene steps into place at 12 frames a second in the first
// seconds after the app opens, like stop motion, then is still. With reduced motion it starts settled.

import { useEffect, useLayoutEffect, useState, type ReactNode } from 'react';
import { LEAF, WAVE } from '@/lib/mark.generated';
import { PaperLeaf } from './PaperLeaf';
import { stillWanted } from '@/lib/look';

const useBeforePaint = typeof window === 'undefined' ? useEffect : useLayoutEffect;

/** When the window's page loaded, so the opening plays only when the app has just opened */
const opened = typeof performance === 'undefined' ? 0 : performance.now();
const FRAME = 1000 / 12;
const LENGTH_MS = 1800;

/** 0 to 1 for a piece that starts `delay` seconds in and takes `duration`, eased to rest */
export function settle(t: number, delay: number, duration: number) {
  const x = Math.min(Math.max((t - delay) / duration, 0), 1);
  return 1 - Math.pow(1 - x, 3);
}

/** A steady pseudo-random number in [0, 1) for a value, so torn edges look the same every time */
export function hash(v: number) {
  const s = Math.sin(v * 12.9898) * 43758.5453;
  return s - Math.floor(s);
}

/** When the opening began: one clock, so going from Home to the welcome carries it on, not over again */
let began: number | null = null;

/** Seconds since the opening began, on a 12 frame clock; a large number once it is over */
function useStopMotion() {
  const [t, setT] = useState(0);
  useBeforePaint(() => {
    const late = performance.now() - opened > 3000;
    const still = stillWanted();
    if (late || still || navigator.webdriver) {
      setT(100);
      return;
    }
    const start = (began ??= performance.now());
    const id = window.setInterval(() => {
      const s = (performance.now() - start) / 1000;
      if (s * 1000 >= LENGTH_MS) {
        setT(100);
        window.clearInterval(id);
      } else setT(s);
    }, FRAME);
    return () => window.clearInterval(id);
  }, []);
  return t;
}

const mix = (token: string, share: number) => `color-mix(in srgb, rgb(var(--${token})) ${Math.round(share * 100)}%, rgb(var(--paper)))`;

type Layer = readonly [base: number, amp: number, cycles: number, phase: number, colour: string];

/** Home's sheets, back to front: where the edge sits (share of height), its swell, waves, phase, colour */
const LAYERS: Layer[] = [
  [0.24, 13, 1.15, 0.4, mix('sage', 0.42)],
  [0.36, 15, 0.9, 2.1, 'rgb(var(--accent-tint))'],
  [0.47, 17, 1.35, 4.0, mix('accent', 0.36)],
  [0.59, 14, 1.05, 1.2, 'rgb(var(--surface))'],
  [0.7, 16, 1.3, 3.3, mix('accent', 0.55)],
  [0.8, 12, 0.85, 5.1, mix('accent', 0.74)],
  // The page itself, so the scene ends in a torn edge rather than a straight line
  [0.93, 7, 1.0, 0.9, 'rgb(var(--paper))'],
];

/** One sheet in a W by H box: a soft wave with a slightly torn edge, filled to past the bottom */
export function sheet(W: number, H: number, [base, amp, cycles, phase]: Layer) {
  const points: string[] = [];
  for (let x = 0; x <= W + 2; x += 2) {
    const u = (x / W) * 2 * Math.PI * cycles + phase;
    const wave = 0.75 * Math.sin(u) + 0.25 * Math.sin(2.4 * u + 1.3);
    const tear = (hash(x * 0.37 + phase * 11) - 0.5) * 1.6;
    points.push(`${x},${(H * base + amp * wave + tear).toFixed(1)}`);
  }
  return `M${points.join('L')}L${W + 2},${H + 60}L0,${H + 60}Z`;
}

/** A torn edge along a W by 7 box: jagged at the top, filled to the bottom (flip it for a bottom edge) */
export function tornEdge(W: number, seed: number) {
  const points: string[] = [];
  for (let x = 0; x <= W; x += 3) {
    const y = 1 + hash(x * 0.53 + seed * 7.1) * 3.2 + Math.sin(x / 37 + seed) * 1.1;
    points.push(`${x},${y.toFixed(1)}`);
  }
  return `M0,7L${points.join('L')}L${W},7Z`;
}

/** A piece of torn paper: the summary's cream sheet or the notes' peach slip */
export function Torn({ tone, seed = 1, label, children }: { tone: 'sheet' | 'slip'; seed?: number; label?: string; children: ReactNode }) {
  const W = 600;
  return (
    <section className={`torn torn-${tone}`} aria-label={label}>
      <svg className="top" viewBox={`0 0 ${W} 7`} preserveAspectRatio="none" aria-hidden="true" focusable="false">
        <path d={tornEdge(W, seed)} />
      </svg>
      <div className="torn-body">{children}</div>
      <svg className="bottom" viewBox={`0 0 ${W} 7`} preserveAspectRatio="none" aria-hidden="true" focusable="false" style={{ transform: 'scaleY(-1)' }}>
        <path d={tornEdge(W, seed + 3)} />
      </svg>
    </section>
  );
}

/** The sidebar's right edge, torn */
export function SidebarEdge() {
  const H = 900;
  const points: string[] = [];
  for (let y = 0; y <= H; y += 3) points.push(`${(1 + hash(y * 0.41 + 2) * 3.4 + Math.sin(y / 41) * 1.2).toFixed(1)},${y}`);
  return (
    <svg className="sidebar-edge" viewBox={`0 0 7 ${H}`} preserveAspectRatio="none" aria-hidden="true" focusable="false">
      <path d={`M0,0L${points.join('L')}L0,${H}Z`} style={{ fill: 'rgb(var(--surface))' }} />
    </svg>
  );
}

/** Torn terracotta and sage paper in the window's top right corner */
export function Corner() {
  const W = 250;
  const H = 92;
  const edge = (cx: number, cy: number, rx: number, ry: number, seed: number) => {
    // A torn oval quarter coming in from the corner
    const points: string[] = [];
    for (let a = 0; a <= 90; a += 2.5) {
      const r = (a * Math.PI) / 180;
      const jag = 1 + (hash(a * 0.7 + seed) - 0.5) * 0.05;
      points.push(`${(cx - Math.cos(r) * rx * jag).toFixed(1)},${(cy + Math.sin(r) * ry * jag).toFixed(1)}`);
    }
    return `M${W},0L${points.join('L')}L${W},${H}Z`;
  };
  return (
    <svg className="corner" viewBox={`0 0 ${W} ${H}`} aria-hidden="true" focusable="false">
      <path d={edge(W, -6, 230, 74, 3)} style={{ fill: mix('accent', 0.62), filter: 'drop-shadow(0 1px 2px rgb(var(--shadow) / 0.16))' }} />
      <path d={edge(W, -6, 120, 96, 9)} style={{ fill: mix('sage-leaf', 0.8), filter: 'drop-shadow(-1px 1px 2px rgb(var(--shadow) / 0.16))' }} />
    </svg>
  );
}

/** The app's leaf, still, in a colour */
export function LeafMark({ size = 32, colour = 'rgb(var(--accent))', vein = true }: { size?: number; colour?: string; vein?: boolean }) {
  return (
    <svg viewBox="28 22 456 456" width={size} height={size} aria-hidden="true" focusable="false" style={{ flexShrink: 0 }}>
      <path d={LEAF} style={{ fill: colour }} />
      {vein && <path d={WAVE} fill="none" style={{ stroke: 'rgb(var(--paper))' }} strokeWidth="26" strokeLinecap="round" strokeLinejoin="round" />}
    </svg>
  );
}

/**
 * The leaf in cut paper: it drops onto the paper, then its vein draws itself. With `progress` (0
 * to 1) the vein is drawn only that far, over a faint one: how much of a download is here.
 */
function RecordLeaf({ size, progress }: { size: number; progress?: number }) {
  const t = useStopMotion();
  const land = settle(t, 0.55, 0.35);
  const vein = settle(t, 0.85, 0.7);
  return (
    <svg
      aria-hidden="true"
      focusable="false"
      viewBox="28 22 456 456"
      width={size}
      height={size}
      style={{
        transform: `scale(${1.12 - 0.12 * land})`,
        opacity: land > 0 ? 1 : 0,
        overflow: 'visible',
        filter: `drop-shadow(1px ${1 + 3 * land}px ${(2 + 4 * land) / 2}px rgb(var(--shadow) / 0.18))`,
      }}
    >
      <PaperLeaf size={size} seed={1} />
      {progress !== undefined && (
        <path d={WAVE} fill="none" style={{ stroke: 'rgb(var(--paper))' }} strokeOpacity="0.32" strokeWidth="26" strokeLinecap="round" strokeLinejoin="round" />
      )}
      <path
        d={WAVE}
        pathLength={1}
        data-vein
        visibility={progress === 0 ? 'hidden' : undefined}
        fill="none"
        style={{ stroke: 'rgb(var(--paper))' }}
        strokeWidth="26"
        strokeLinecap="round"
        strokeLinejoin="round"
        strokeDasharray="1 1"
        strokeDashoffset={1 - vein * (progress ?? 1)}
      />
    </svg>
  );
}

/** Home's scene: its height in a window this high, and its leaf. The welcome ends at the same. */
export const homeBand = (windowHeight: number) => Math.round(Math.min(250, Math.max(170, windowHeight * 0.28)));
export const HOME_LEAF = 130;

/** Home's paper scene, the full width of its box, with the leaf in the middle */
export function PaperBand({ height, leaf = 170, onLeaf, leafLabel = 'Record', busy = false, progress }: { height: number; leaf?: number; onLeaf?: () => void; leafLabel?: string; busy?: boolean; progress?: number }) {
  const t = useStopMotion();
  const W = 1200;
  const sun = settle(t, 0.35, 0.6);
  return (
    <div data-paper-band style={{ position: 'relative', width: '100%', height, overflow: 'hidden' }}>
      <span
        aria-hidden="true"
        style={{
          position: 'absolute',
          width: 74,
          height: 74,
          borderRadius: '50%',
          left: 'calc(80% - 37px)',
          top: height * (0.34 - 0.14 * sun) - 37,
          opacity: sun > 0 ? 1 : 0,
          background: 'rgb(var(--accent) / 0.42)',
        }}
      />
      <svg aria-hidden="true" focusable="false" viewBox={`0 0 ${W} ${height}`} preserveAspectRatio="none" style={{ position: 'absolute', inset: 0, width: '100%', height: '100%', overflow: 'visible' }}>
        {LAYERS.map((layer, i) => {
          const p = settle(t, i * 0.08, 0.45);
          return (
            <path
              key={i}
              d={sheet(W, height, layer)}
              style={{ fill: layer[4], filter: 'drop-shadow(0 -1.5px 3px rgb(var(--shadow) / 0.14))', opacity: p > 0 ? 1 : 0 }}
              transform={`translate(0 ${((1 - p) * (26 + i * 6)).toFixed(1)})`}
            />
          );
        })}
      </svg>
      {/* More grain on the paper than on the sky above it */}
      <div aria-hidden="true" className="grain" style={{ maskImage: 'linear-gradient(transparent 14%, black 30%)', WebkitMaskImage: 'linear-gradient(transparent 14%, black 30%)' }} />
      <div style={{ position: 'absolute', left: '50%', top: height * 0.52, transform: 'translate(-50%, -50%)' }}>
        {onLeaf ? (
          <button type="button" className="leaf-button" aria-label={leafLabel} onClick={onLeaf} disabled={busy} aria-busy={busy}>
            <RecordLeaf size={leaf} progress={progress} />
          </button>
        ) : (
          <RecordLeaf size={leaf} progress={progress} />
        )}
      </div>
    </div>
  );
}

'use client';

// Home's paper scene, as on the iPhone and iPad (plan PAD7): torn paper layers like sound waves under a
// low paper sun, and the app's leaf, its vein a line of sound, as the record button. In the first
// seconds after the app opens the layers step into place at 12 frames a second, like stop motion,
// and the vein draws itself; then everything is still. With reduced motion it starts settled.

import Link from 'next/link';
import { useEffect, useLayoutEffect, useState, type CSSProperties, type ReactNode } from 'react';

// Before the first paint in the window; on the build's prerender, which has no window, a plain effect
const useBeforePaint = typeof window === 'undefined' ? useEffect : useLayoutEffect;
import { LEAF, WAVE } from '@/lib/mark.generated';

/** When this window's page loaded, so the opening plays only when the app has just opened */
const opened = typeof performance === 'undefined' ? 0 : performance.now();

const FRAME = 1000 / 12;
const LENGTH = 1800;

/** 0 to 1 for a piece that starts `delay` seconds in and takes `duration`, eased to rest */
export function settle(t: number, delay: number, duration: number) {
  const x = Math.min(Math.max((t - delay) / duration, 0), 1);
  return 1 - Math.pow(1 - x, 3);
}

/** Seconds since the opening began, on a 12 frame clock; a large number once it is over */
function useStopMotion() {
  // The same first value on the prerender and in the window, so the page hydrates cleanly
  const [t, setT] = useState(0);
  useBeforePaint(() => {
    const late = performance.now() - opened > 3000;
    const still = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;
    if (late || still) {
      setT(100);
      return;
    }
    const start = performance.now();
    const id = window.setInterval(() => {
      const s = (performance.now() - start) / 1000;
      if (s * 1000 >= LENGTH) {
        setT(100);
        window.clearInterval(id);
      } else setT(s);
    }, FRAME);
    return () => window.clearInterval(id);
  }, []);
  return t;
}

export const mix = (token: string, share: number) => `color-mix(in srgb, rgb(var(--${token})) ${Math.round(share * 100)}%, rgb(var(--paper)))`;

/** The sheets, back to front: where the edge sits (share of height), its height in px, waves, phase, colour */
const LAYERS: [number, number, number, number, string][] = [
  [0.24, 13, 1.15, 0.4, mix('sage', 0.42)],
  [0.36, 15, 0.9, 2.1, 'rgb(var(--accent-tint))'],
  [0.47, 17, 1.35, 4.0, mix('accent', 0.36)],
  [0.59, 14, 1.05, 1.2, 'rgb(var(--surface))'],
  [0.7, 16, 1.3, 3.3, mix('accent', 0.55)],
  [0.8, 12, 0.85, 5.1, mix('accent', 0.74)],
  // The page itself, so the scene ends in a torn edge rather than a straight line
  [0.93, 7, 1.0, 0.9, 'rgb(var(--paper))'],
];

export const hash = (v: number) => {
  const s = Math.sin(v * 12.9898) * 43758.5453;
  return s - Math.floor(s);
};

/** One sheet: a soft wave with a slightly torn edge, filled past the bottom. In a W by H box.
 *  `seed` fixes the torn unevenness when the wave moves, so only its swell changes (the voice bands). */
export function sheet(W: number, H: number, [base, amp, cycles, phase]: readonly [number, number, number, number, ...unknown[]], seed = phase) {
  const points: string[] = [];
  for (let x = 0; x <= W + 2; x += 2) {
    const u = (x / W) * 2 * Math.PI * cycles + phase;
    const wave = 0.75 * Math.sin(u) + 0.25 * Math.sin(2.4 * u + 1.3);
    const tear = (hash(x * 0.37 + seed * 11) - 0.5) * 1.6;
    points.push(`${x},${(H * base + amp * wave + tear).toFixed(1)}`);
  }
  return `M${points.join('L')}L${W + 2},${H + 60}L0,${H + 60}Z`;
}

/** Fine paper grain, from the browser's own noise */
export const GRAIN: CSSProperties = {
  backgroundImage:
    "url(\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='160' height='160'%3E%3Cfilter id='n'%3E%3CfeTurbulence type='fractalNoise' baseFrequency='.9' numOctaves='2' stitchTiles='stitch'/%3E%3CfeColorMatrix values='0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 .09 0'/%3E%3C/filter%3E%3Crect width='160' height='160' filter='url(%23n)'/%3E%3C/svg%3E\")",
};

/** The paper scene, the full width of its box, with `children` (the leaf) in the middle */
export function PaperBand({ height, children }: { height: number; children?: ReactNode }) {
  const t = useStopMotion();
  const W = 1200;
  const sun = settle(t, 0.35, 0.6);
  return (
    <div data-paper-band className="relative w-full overflow-hidden" style={{ height }}>
      <span
        aria-hidden="true"
        className="absolute rounded-full"
        style={{ width: 74, height: 74, left: 'calc(80% - 37px)', top: height * (0.34 - 0.14 * sun) - 37, opacity: sun > 0 ? 1 : 0, background: 'rgb(var(--accent) / 0.42)' }}
      />
      <svg aria-hidden="true" focusable="false" viewBox={`0 0 ${W} ${height}`} preserveAspectRatio="none" className="absolute inset-0 h-full w-full overflow-visible">
        {LAYERS.map((layer, i) => {
          const p = settle(t, i * 0.08, 0.45);
          return (
            <path
              key={i}
              d={sheet(W, height, layer)}
              style={{ fill: layer[4], filter: 'drop-shadow(0 -1.5px 3px rgb(0 0 0 / 0.14))', opacity: p > 0 ? 1 : 0 }}
              transform={`translate(0 ${((1 - p) * (26 + i * 6)).toFixed(1)})`}
            />
          );
        })}
      </svg>
      {/* More grain on the paper than on the sky above it */}
      <div aria-hidden="true" className="pointer-events-none absolute inset-0" style={{ ...GRAIN, maskImage: 'linear-gradient(transparent 14%, black 30%)', WebkitMaskImage: 'linear-gradient(transparent 14%, black 30%)' }} />
      {children && <div className="absolute left-1/2 -translate-x-1/2 -translate-y-1/2" style={{ top: height * 0.52 }}>{children}</div>}
    </div>
  );
}

/** The leaf in cut paper: it drops onto the paper, then its vein draws itself. */
export function RecordLeaf({ size = 170 }: { size?: number }) {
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
        filter: `drop-shadow(2px ${2 + 5 * land}px ${(4 + 6 * land) / 2}px rgb(0 0 0 / 0.28))`,
      }}
    >
      <path d={LEAF} style={{ fill: 'rgb(var(--accent))' }} />
      <path d={LEAF} fill="none" stroke="rgb(255 255 255 / 0.22)" strokeWidth="3" />
      <path
        d={WAVE}
        pathLength={1}
        fill="none"
        style={{ stroke: 'rgb(var(--paper))' }}
        strokeWidth="26"
        strokeLinecap="round"
        strokeLinejoin="round"
        strokeDasharray="1 1"
        strokeDashoffset={1 - vein}
      />
    </svg>
  );
}

/** A small still scrap of the paper scene, for empty pages */
export function PaperScrap({ width = 240, className = '' }: { width?: number; className?: string }) {
  return (
    <div
      aria-hidden="true"
      className={`mx-auto ${className}`}
      style={{ width, maskImage: 'radial-gradient(closest-side, black 60%, transparent)', WebkitMaskImage: 'radial-gradient(closest-side, black 60%, transparent)' }}
    >
      <PaperBand height={Math.round(width / 2)}>
        <RecordLeaf size={Math.round(width * 0.22)} />
      </PaperBand>
    </div>
  );
}

/** The pale torn strip behind a page's title (Settings, People) */
export function PaperStrip({ height = 118 }: { height?: number }) {
  const W = 1200;
  const pale: (typeof LAYERS)[number][] = [
    [0.38, 10, 1.1, 0.7, mix('sage', 0.22)],
    [0.58, 11, 0.9, 2.6, 'rgb(var(--accent-tint))'],
    [0.82, 7, 1.0, 4.4, 'rgb(var(--paper))'],
  ];
  return (
    <svg aria-hidden="true" focusable="false" viewBox={`0 0 ${W} ${height}`} preserveAspectRatio="none" className="pointer-events-none absolute inset-x-0 top-0 w-full" style={{ height }}>
      {pale.map((layer, i) => (
        <path key={i} d={sheet(W, height, layer)} style={{ fill: layer[4], filter: 'drop-shadow(0 -1px 2px rgb(0 0 0 / 0.1))' }} />
      ))}
    </svg>
  );
}

const link = 'inline-flex min-h-6 items-center rounded-sm text-sm text-ink underline decoration-line underline-offset-4 hover:text-accent-strong hover:decoration-accent-strong focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-strong';

/** Home when nothing is recording: the title, the paper scene with the leaf to record, and text links */
export function PaperHome({
  onRecord,
  onNewMeeting,
  onThoughts,
  continueTitle,
  onContinue,
  disabled,
  top,
  bottom,
}: {
  onRecord: () => void;
  onNewMeeting: () => void;
  onThoughts: () => void;
  continueTitle?: string;
  onContinue?: () => void;
  disabled?: boolean;
  top?: ReactNode;
  bottom?: ReactNode;
}) {
  const [band, setBand] = useState(320);
  useEffect(() => {
    const fit = () => setBand(Math.round(Math.min(360, Math.max(260, window.innerHeight * 0.36))));
    fit();
    window.addEventListener('resize', fit);
    return () => window.removeEventListener('resize', fit);
  }, []);
  // Set in the window, not at build time
  const [today, setToday] = useState('');
  useEffect(() => setToday(new Date().toLocaleDateString(undefined, { weekday: 'long', month: 'long', day: 'numeric' })), []);
  return (
    <div data-testid="paper-home" className="fixed bottom-0 right-0 top-0 z-[5] flex flex-col overflow-y-auto bg-paper" style={{ left: 'var(--sidebar-width, 4rem)' }}>
      <div aria-hidden="true" className="pointer-events-none absolute inset-0" style={{ ...GRAIN, opacity: 0.45 }} />
      {top}
      <div className="relative m-auto flex w-full flex-col items-center py-10 text-center">
        <h1 className="font-serif text-4xl text-ink">Record &amp; Transcribe</h1>
        <p className="mt-1 min-h-5 text-sm text-ink-muted">{today}</p>
        <div className="mt-4 w-full">
          <PaperBand height={band}>
            <button
              type="button"
              aria-label="Start recording"
              title="Start recording"
              onClick={onRecord}
              disabled={disabled}
              className="block rounded-full transition-transform duration-200 hover:-translate-y-1 focus-visible:outline-none focus-visible:ring-4 focus-visible:ring-accent-strong/60 disabled:opacity-50"
            >
              <RecordLeaf size={170} />
            </button>
          </PaperBand>
        </div>
        <p className="mt-2 text-sm text-ink-muted">Tap the leaf to record</p>
        <div className="mt-4 flex flex-wrap items-center justify-center gap-x-6 gap-y-2">
          <button type="button" className={link} onClick={onNewMeeting}>New meeting</button>
          <Link className={link} href="/settings?tab=recording">Recording options</Link>
          <button type="button" className={link} onClick={onThoughts} disabled={disabled}>Record my thoughts</button>
        </div>
        {continueTitle && onContinue && !disabled && (
          <button
            type="button"
            onClick={onContinue}
            title="Record more onto your most recent recording"
            className="mt-4 min-h-6 max-w-[90%] truncate rounded-sm text-sm text-ink-muted hover:text-accent-strong focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-strong"
          >
            Continue “{continueTitle}”
          </button>
        )}
        {bottom && <div className="mt-6">{bottom}</div>}
      </div>
    </div>
  );
}

/** A folder, as a small paper leaf in the folder's colour */
export function FolderLeaf({ token, size = 16, className = '' }: { token: string; size?: number; className?: string }) {
  return (
    <svg aria-hidden="true" focusable="false" viewBox="28 22 456 456" width={size} height={size} className={`flex-shrink-0 ${className}`}>
      <path d={LEAF} style={{ fill: `rgb(var(${token}))` }} />
    </svg>
  );
}

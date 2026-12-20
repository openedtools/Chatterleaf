'use client';

// The recording view in the same cut paper as Home (plan PAD11, after the iPhone's PAD10): a flat
// line into the app's leaf that waves near it when someone speaks, quiet paper buttons, the newest
// lines on small torn notes, and a vine that grows along the foot of the transcript as the meeting
// goes on. What moves steps at 12 frames a second, like stop motion, and lies still while paused.

import { invoke } from '@tauri-apps/api/core';
import { useEffect, useId, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import { GRAIN, hash } from './HomePaper';
import { LEAF } from '@/lib/mark.generated';
import { peakFromLevel, VoiceGate } from '@/lib/voiceGate';

const FRAME = 1000 / 12;
const useBeforePaint = typeof window === 'undefined' ? useEffect : useLayoutEffect;

/** Whether the person asked for less motion */
function useReducedMotion() {
  const [reduce, setReduce] = useState(false);
  useEffect(() => {
    const query = window.matchMedia?.('(prefers-reduced-motion: reduce)');
    if (!query) return;
    setReduce(query.matches);
    const change = () => setReduce(query.matches);
    query.addEventListener?.('change', change);
    return () => query.removeEventListener?.('change', change);
  }, []);
  return reduce;
}

/** The size of an element, kept current as it changes */
function useSize<T extends HTMLElement>() {
  const ref = useRef<T>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  useBeforePaint(() => {
    const el = ref.current;
    if (!el) return;
    const measure = () => setSize((old) => (old.w === el.offsetWidth && old.h === el.offsetHeight ? old : { w: el.offsetWidth, h: el.offsetHeight }));
    measure();
    if (typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);
  return [ref, size] as const;
}

/** The line's height at each point: flat at the ends, rising and falling near the leaf with the voice */
function leafLinePoints(width: number, height: number, leafSize: number, voice: number, phase: number) {
  const mid = height / 2;
  const center = width / 2;
  // The square root lets ordinary speech reach most of the height; the narrow spread keeps the
  // wave inside the leaf, like the logo
  const amplitude = leafSize * 0.27 * Math.sqrt(voice);
  const spread = leafSize * 0.22;
  const points: string[] = [];
  for (let x = 0; x <= width; x += 2) {
    const d = (x - center) / spread;
    const swell = amplitude * Math.exp(-d * d);
    const y = mid + swell * Math.sin(x / 6.5 + phase) * (0.7 + 0.3 * Math.sin(x / 17 - phase * 0.6));
    points.push(`${x},${y.toFixed(2)}`);
  }
  return points.join(' ');
}

const LEAF_MASK = `url("data:image/svg+xml,${encodeURIComponent(`<svg xmlns='http://www.w3.org/2000/svg' viewBox='28 22 456 456'><path d='${LEAF}'/></svg>`)}")`;

/**
 * A flat sage line running into the app's leaf (as on the iPhone, after the owner's test of its
 * build): only around the leaf does it rise and fall, and only when someone speaks over the room's
 * own noise (VoiceGate, fed the recording's level). Inside the leaf the line shows in paper, like
 * the vein of the logo. Whole frames at 12 a second; nothing moves while silent or paused, and with
 * reduced motion the line still swells with the voice but does not travel.
 */
export function LeafLine({ paused, height = 118, leafSize = 100 }: { paused: boolean; height?: number; leafSize?: number }) {
  const reduce = useReducedMotion();
  const [ref, { w: width }] = useSize<HTMLDivElement>();
  const clip = `leaf-line-${useId().replace(/:/g, '')}`;
  const [{ voice, frame }, setTick] = useState({ voice: 0, frame: 0 });
  useEffect(() => {
    if (paused) {
      setTick((t) => (t.voice === 0 ? t : { voice: 0, frame: t.frame }));
      return;
    }
    const gate = new VoiceGate();
    let stopped = false;
    const id = window.setInterval(async () => {
      const level = await invoke<number>('api_recording_level').catch(() => 0);
      if (stopped) return;
      const heard = gate.hear(peakFromLevel(level));
      const now = Math.floor(performance.now() / FRAME);
      // Silence after silence changes nothing, so the line lies still without redrawing
      setTick((t) => (heard === 0 && t.voice === 0 ? t : { voice: heard, frame: now }));
    }, FRAME);
    return () => {
      stopped = true;
      window.clearInterval(id);
    };
  }, [paused]);

  const loud = paused ? 0 : voice;
  const phase = reduce || loud === 0 ? 0 : (frame % 1000) * 1.3;
  const mid = height / 2;
  const center = width / 2;
  const leafAt = `translate(${(center - leafSize / 2).toFixed(1)} ${(mid - leafSize / 2).toFixed(1)}) scale(${leafSize / 456}) translate(-28 -22)`;
  const line = width > 0 ? leafLinePoints(width, height, leafSize, loud, phase) : '';
  return (
    <div ref={ref} data-leaf-line data-paused={paused} data-voice={loud.toFixed(2)} aria-hidden="true" className="pointer-events-none relative w-full" style={{ height }}>
      {width > 0 && (
        <svg focusable="false" width={width} height={height} viewBox={`0 0 ${width} ${height}`} className="absolute inset-0 overflow-visible">
          <defs>
            <clipPath id={clip}>
              <path d={LEAF} transform={leafAt} />
            </clipPath>
          </defs>
          <polyline points={line} fill="none" style={{ stroke: 'rgb(var(--sage))' }} strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round" />
          <path d={LEAF} transform={leafAt} style={{ fill: 'rgb(var(--accent))', filter: 'drop-shadow(1px 2px 3px rgb(0 0 0 / 0.28))' }} />
          <polyline points={line} clipPath={`url(#${clip})`} fill="none" style={{ stroke: 'rgb(var(--paper))' }} strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      )}
      {/* Grain on the leaf alone, so it reads as cut paper */}
      <div
        className="absolute left-1/2 top-1/2 -translate-x-1/2 -translate-y-1/2"
        style={{ width: leafSize, height: leafSize, ...GRAIN, opacity: 0.6, maskImage: LEAF_MASK, WebkitMaskImage: LEAF_MASK, maskSize: '100% 100%', WebkitMaskSize: '100% 100%' }}
      />
    </div>
  );
}

/** A slip of paper with a slightly uneven, torn rim, in a w by h box, 1 px in from its edges */
export function tornSlip(w: number, h: number, seed = 0) {
  const step = 3;
  const r = 6;
  const [x0, y0, x1, y1] = [1, 1, w - 1, h - 1];
  const jitter = (v: number) => (hash(v + seed) - 0.5) * 1.6;
  const points: string[] = [];
  const at = (x: number, y: number) => points.push(`${x.toFixed(1)},${y.toFixed(1)}`);
  // Along the four sides, each point nudged a little in or out
  for (let x = x0 + r; x < x1 - r; x += step) at(x, y0 + jitter(x * 0.31));
  for (let y = y0 + r; y < y1 - r; y += step) at(x1 + jitter(y * 0.47 + 7), y);
  for (let x = x1 - r; x > x0 + r; x -= step) at(x, y1 + jitter(x * 0.29 + 13));
  for (let y = y1 - r; y > y0 + r; y -= step) at(x0 + jitter(y * 0.41 + 19), y);
  return points.length ? `M${points.join('L')}Z` : '';
}

/**
 * The paper behind a button or note: a torn slip in `fill`, with grain and a soft shadow. It fills
 * its parent, which must be `relative isolate`, and sits behind the parent's content.
 */
export function PaperSlip({ fill, seed = 0, className = '' }: { fill: string; seed?: number; className?: string }) {
  const [ref, { w, h }] = useSize<HTMLSpanElement>();
  const d = w > 0 && h > 0 ? tornSlip(w, h, seed) : '';
  const paper: CSSProperties = {
    clipPath: d ? `path('${d}')` : undefined,
    backgroundColor: fill,
    backgroundImage: GRAIN.backgroundImage,
    opacity: d ? 1 : 0,
  };
  return (
    <span ref={ref} aria-hidden="true" data-paper-slip className={`pointer-events-none absolute inset-0 -z-10 ${className}`}>
      <span className="absolute inset-0" style={paper} />
    </span>
  );
}

/** One of the newest lines of the live transcript, on a small torn note, a little askew */
export function PaperNote({ index, children }: { index: number; children: ReactNode }) {
  return (
    <div
      data-paper-note
      className="relative isolate px-3.5 py-2.5"
      style={{ transform: `rotate(${index % 2 === 0 ? -0.5 : 0.4}deg)` }}
    >
      <PaperSlip fill="rgb(var(--surface))" seed={(index % 7) * 2.3} className="[filter:drop-shadow(0_2px_2.5px_rgb(0_0_0/0.12))]" />
      {children}
    </div>
  );
}

/** "Recording" with a small terracotta dot, or "Paused" with a sage pause mark, and the time */
export function RecordingHeading({ paused, seconds }: { paused: boolean; seconds: number }) {
  const total = Math.max(0, Math.floor(seconds));
  const clock = `${Math.floor(total / 60).toString().padStart(2, '0')}:${(total % 60).toString().padStart(2, '0')}`;
  return (
    <div className="flex flex-col items-center gap-1 text-center">
      <div className="flex items-center gap-2.5">
        {paused ? (
          <svg aria-hidden="true" focusable="false" viewBox="0 0 20 20" width="18" height="18">
            <circle cx="10" cy="10" r="10" style={{ fill: 'rgb(var(--sage))' }} />
            <rect x="6.5" y="5.5" width="2.4" height="9" rx="0.8" style={{ fill: 'rgb(var(--paper))' }} />
            <rect x="11.1" y="5.5" width="2.4" height="9" rx="0.8" style={{ fill: 'rgb(var(--paper))' }} />
          </svg>
        ) : (
          <span aria-hidden="true" className="h-2.5 w-2.5 rounded-full bg-accent" />
        )}
        <h2 className="font-serif text-3xl text-ink">{paused ? 'Paused' : 'Recording'}</h2>
      </div>
      <span className="font-serif text-5xl leading-tight tabular-nums text-ink" aria-label={`Recorded ${clock}`}>{clock}</span>
    </div>
  );
}

/**
 * A thin vine along the foot of the transcript that grows as the meeting goes on: the width holds
 * 15 minutes and longer meetings are drawn closer together, a leaf a minute (at most 14 across,
 * one up, one down), a bud at the tip. It follows the recorded time, so it stops while paused.
 */
export function GrowingVine({ seconds, className = '', style }: { seconds: number; className?: string; style?: CSSProperties }) {
  const [ref, { w: size }] = useSize<HTMLDivElement>();
  const height = 34;
  const inset = 6;
  const width = Math.max(0, size - inset * 2);
  const span = Math.max(15 * 60, seconds);
  const every = 60 * Math.max(1, Math.ceil(span / 60 / 14));
  const grown = width * Math.min(Math.max(seconds, 0) / span, 1);
  const mid = height * 0.62;
  const stemY = (x: number) => mid + 2.5 * Math.sin(x / 26);

  const stem: string[] = [];
  for (let x = 0; ; x = Math.min(x + 3, grown)) {
    stem.push(`${(inset + x).toFixed(1)},${stemY(x).toFixed(1)}`);
    if (x >= grown) break;
  }
  const leafSize = 18;
  const leaves: ReactNode[] = [];
  for (let k = 1; k * every <= seconds; k++) {
    const at = width * ((k * every) / span);
    const up = k % 2 === 0;
    const turn = ((up ? -0.9 : 0.35) * 180) / Math.PI;
    leaves.push(
      <path
        key={k}
        d={LEAF}
        transform={`translate(${(inset + at).toFixed(1)} ${stemY(at).toFixed(1)}) rotate(${turn.toFixed(1)}) translate(${-leafSize * 0.15} ${-leafSize * 0.85}) scale(${leafSize / 456}) translate(-28 -22)`}
        style={{ fill: `rgb(var(--sage) / ${up ? 0.95 : 0.75})` }}
      />,
    );
  }
  return (
    <div ref={ref} data-vine data-leaves={leaves.length} aria-hidden="true" className={`pointer-events-none ${className}`} style={{ height, ...style }}>
      {width > 0 && (
        <svg focusable="false" width={size} height={height} className="overflow-visible">
          {grown > 1 && <polyline points={stem.join(' ')} fill="none" style={{ stroke: 'rgb(var(--sage))' }} strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />}
          {leaves}
          {grown > 1 && <circle cx={inset + grown} cy={stemY(grown)} r="2.5" style={{ fill: 'rgb(var(--sage))' }} />}
        </svg>
      )}
    </div>
  );
}

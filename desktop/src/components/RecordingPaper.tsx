'use client';

// The recording in cut paper (plan PAD11, after the iPhone's PAD10): a flat line into the app's
// leaf that waves near it only when someone speaks, quiet paper buttons, the newest lines on small
// torn notes, and a vine that grows along the foot as the meeting goes on. What moves steps at 12
// frames a second, like stop motion, and lies still while paused or silent.

import { memo, useEffect, useId, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import { LEAF } from '@/lib/mark.generated';
import { PaperLeaf, tornLeafClip } from './PaperLeaf';
import { VoiceGate } from '@/lib/voiceGate';
import { clock } from '@/lib/recording';
import { hash } from './Paper';
import { useRecorder } from './Recorder';
import { stillWanted } from '@/lib/look';

const useBeforePaint = typeof window === 'undefined' ? useEffect : useLayoutEffect;
const FRAME = 1000 / 12;

/** Whether the person asked for less motion */
export function useReducedMotion() {
  const [reduce, setReduce] = useState(false);
  useEffect(() => {
    const query = window.matchMedia?.('(prefers-reduced-motion: reduce)');
    if (!query) return;
    const change = () => setReduce(stillWanted());
    change();
    query.addEventListener?.('change', change);
    window.addEventListener('look-changed', change);
    return () => {
      query.removeEventListener?.('change', change);
      window.removeEventListener('look-changed', change);
    };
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

/** The line's height along its width: flat at the ends, rising and falling near the leaf with the voice */
function leafLinePoints(width: number, height: number, leafSize: number, voice: number, phase: number) {
  const mid = height / 2;
  const center = width / 2;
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


/** The voice, 0 to 1, from the recording's levels through the voice gate, at 12 readings a second */
function useVoice(paused: boolean) {
  const { onLevel } = useRecorder();
  const [tick, setTick] = useState({ voice: 0, frame: 0 });
  useEffect(() => {
    if (paused) {
      setTick((t) => (t.voice === 0 ? t : { voice: 0, frame: t.frame }));
      return;
    }
    const gate = new VoiceGate();
    return onLevel((peak) => {
      const heard = gate.hear(peak);
      const frame = Math.floor(performance.now() / FRAME);
      // Silence after silence changes nothing, so the line lies still without redrawing
      setTick((t) => (heard === 0 && t.voice === 0 ? t : { voice: heard, frame }));
    });
  }, [paused, onLevel]);
  return tick;
}

const LAYER: CSSProperties = { position: 'absolute', inset: 0 };

/** The leaf on its own layer: made again only when its size or place changes */
const StillLeaf = memo(function StillLeaf({ width, height, size, transform }: { width: number; height: number; size: number; transform: string }) {
  return (
    <svg focusable="false" width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ ...LAYER, willChange: 'transform' }}>
      <PaperLeaf size={size} seed={2} transform={transform} />
    </svg>
  );
});

/**
 * A flat sage line running into the app's leaf. Only around the leaf does it rise and fall, and
 * only when someone speaks over the room's own noise. Inside the leaf the line shows in paper,
 * like the vein of the logo. With reduced motion the line swells with the voice but does not travel.
 */
export function LeafLine({ paused, height = 118, leafSize = 100, width: fixed }: { paused: boolean; height?: number; leafSize?: number; width?: number }) {
  const reduce = useReducedMotion();
  const [ref, measured] = useSize<HTMLDivElement>();
  const width = fixed ?? measured.w;
  const clip = `leaf-line-${useId().replace(/:/g, '')}`;
  const { voice, frame } = useVoice(paused);
  const loud = paused ? 0 : voice;
  const phase = reduce || loud === 0 ? 0 : (frame % 1000) * 1.3;
  const mid = height / 2;
  const center = width / 2;
  const leafAt = `translate(${(center - leafSize / 2).toFixed(1)} ${(mid - leafSize / 2).toFixed(1)}) scale(${leafSize / 456}) translate(-28 -22)`;
  const line = width > 0 ? leafLinePoints(width, height, leafSize, loud, phase) : '';
  return (
    <div ref={ref} className="leaf-line" data-leaf-line data-paused={paused} data-voice={loud.toFixed(2)} aria-hidden="true" style={{ height, width: fixed ?? '100%' }}>
      {width > 0 && (
        // Three layers: the line, the leaf (drawn once, its grain never redrawn as the line
        // moves), and the line again in paper inside the leaf
        <div style={{ position: 'relative', width, height }}>
          <svg focusable="false" width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={LAYER}>
            <polyline points={line} fill="none" style={{ stroke: 'rgb(var(--sage))' }} strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round" />
          </svg>
          <StillLeaf width={width} height={height} size={leafSize} transform={leafAt} />
          <svg focusable="false" width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={LAYER}>
            <defs>
              <clipPath id={clip}>
                <path d={tornLeafClip(leafSize, 2)} transform={leafAt} />
              </clipPath>
            </defs>
            <polyline points={line} clipPath={`url(#${clip})`} fill="none" style={{ stroke: 'rgb(var(--paper))' }} strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round" />
          </svg>
        </div>
      )}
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
  for (let x = x0 + r; x < x1 - r; x += step) at(x, y0 + jitter(x * 0.31));
  for (let y = y0 + r; y < y1 - r; y += step) at(x1 + jitter(y * 0.47 + 7), y);
  for (let x = x1 - r; x > x0 + r; x -= step) at(x, y1 + jitter(x * 0.29 + 13));
  for (let y = y1 - r; y > y0 + r; y -= step) at(x0 + jitter(y * 0.41 + 19), y);
  return points.length ? `M${points.join('L')}Z` : '';
}

/** The paper behind a button or note: a torn slip in `fill`, with grain. It fills its parent. */
export function PaperSlip({ fill, seed = 0, shadow = false }: { fill: string; seed?: number; shadow?: boolean }) {
  const [ref, { w, h }] = useSize<HTMLSpanElement>();
  const d = w > 0 && h > 0 ? tornSlip(w, h, seed) : '';
  const paper: CSSProperties = {
    clipPath: d ? `path('${d}')` : undefined,
    backgroundColor: fill,
    opacity: d ? 1 : 0,
  };
  return (
    <span ref={ref} aria-hidden="true" data-paper-slip className={`paper-slip${shadow ? ' with-shadow' : ''}`}>
      <span className="paper-slip-fill" style={paper}>
        <span className="grain" />
      </span>
    </span>
  );
}

/** A quiet slip of cut paper as a button: pale, or terracotta for Stop */
export function PaperButton({
  tone = 'pale',
  seed = 0,
  onClick,
  disabled,
  label,
  children,
  small = false,
}: {
  tone?: 'pale' | 'stop';
  seed?: number;
  onClick: () => void;
  disabled?: boolean;
  label?: string;
  children: ReactNode;
  small?: boolean;
}) {
  return (
    <button type="button" className={`paper-button paper-${tone}${small ? ' small' : ''}`} onClick={onClick} disabled={disabled} aria-label={label}>
      <PaperSlip fill={tone === 'stop' ? 'rgb(var(--accent))' : 'rgb(var(--surface))'} seed={seed} shadow />
      <span className="paper-button-text">{children}</span>
    </button>
  );
}

/** One of the newest lines of the live transcript, on a small torn note, a little askew */
export function PaperNote({ index, children }: { index: number; children: ReactNode }) {
  return (
    <div data-paper-note className="paper-note" style={{ transform: `rotate(${index % 2 === 0 ? -0.5 : 0.4}deg)` }}>
      <PaperSlip fill="rgb(var(--surface))" seed={(index % 7) * 2.3} shadow />
      {children}
    </div>
  );
}

/** "Recording" with a small terracotta dot, or "Paused" with a sage pause mark, and the time */
export function RecordingHeading({ paused, seconds }: { paused: boolean; seconds: number }) {
  const time = clock(seconds);
  return (
    <div className="rec-heading">
      <div className="rec-state">
        {paused ? (
          <svg aria-hidden="true" focusable="false" viewBox="0 0 20 20" width="18" height="18">
            <circle cx="10" cy="10" r="10" style={{ fill: 'rgb(var(--sage))' }} />
            <rect x="6.5" y="5.5" width="2.4" height="9" rx="0.8" style={{ fill: 'rgb(var(--paper))' }} />
            <rect x="11.1" y="5.5" width="2.4" height="9" rx="0.8" style={{ fill: 'rgb(var(--paper))' }} />
          </svg>
        ) : (
          <span aria-hidden="true" className="rec-dot" />
        )}
        <h1>{paused ? 'Paused' : 'Recording'}</h1>
      </div>
      <span className="rec-time" role="timer" aria-label={`Recorded ${time}`}>
        {time}
      </span>
    </div>
  );
}

/**
 * A thin vine along the foot of the transcript that grows as the meeting goes on: the width holds
 * 15 minutes and longer meetings are drawn closer together, a leaf a minute (at most 14 across,
 * one up, one down), a bud at the tip. It follows the recorded time, so it stops while paused.
 */
export function GrowingVine({ seconds }: { seconds: number }) {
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
    <div ref={ref} className="vine" data-vine data-leaves={leaves.length} aria-hidden="true" style={{ height }}>
      {width > 0 && (
        <svg focusable="false" width={size} height={height}>
          {grown > 1 && <polyline points={stem.join(' ')} fill="none" style={{ stroke: 'rgb(var(--sage))' }} strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />}
          {leaves}
          {grown > 1 && <circle cx={inset + grown} cy={stemY(grown)} r="2.5" style={{ fill: 'rgb(var(--sage))' }} />}
        </svg>
      )}
    </div>
  );
}

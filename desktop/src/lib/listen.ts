// Listening to a meeting (a prototype). The audio comes from the app itself, by the meeting's id
// (desktop/src-tauri/src/listen.rs). The short version is worked out here: the moments the summary
// cites, each played from the line it was said in, in the order they were said.

import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { parseBlocks, type Inline } from './markdown';
import type { AudioView, DecisionTime, Segment } from './types';

export const audioSrc = (meetingId: string) => convertFileSrc(meetingId, 'chatterleaf-audio');
export const listenProblem = (meetingId: string) => invoke<string | null>('listen_problem', { meetingId });

/** There is audio on this computer to play */
export const canListen = (a: AudioView | null) => !!a && a.state === 'present' && a.has_folder && a.finalized && !a.elsewhere && a.mode !== 'transcript_only';

// ===== The short version =====

/** A stretch to play, and what the summary says about it */
export type Clip = { from: number; to: number; says: string[] };

/** Heard before the line begins, so its first word is whole */
export const LEAD = 1;
/** A moment is at least this long, going on into the next lines... */
const LEAST = 8;
/** ...and one long speech is cut off here */
const MOST = 40;
/** Moments this close are played as one */
const NEAR = 3;
/** A time this far into a long line starts at the time, not at the line */
const INSIDE = 10;

const words = (nodes: Inline[]): string => nodes.map((n) => ('children' in n ? words(n.children) : n.kind === 'time' ? '' : n.text)).join('');
const times = (nodes: Inline[]): number[] => nodes.flatMap((n) => ('children' in n ? times(n.children) : n.kind === 'time' && n.at != null && n.source === undefined ? [n.at] : []));

/** Every time a summary cites, with the sentence that cites it */
function cited(summary: string | null): { at: number; says: string }[] {
  return parseBlocks(summary ?? '').flatMap((b) => {
    const lines = b.kind === 'list' ? b.items.map((i) => i.children) : b.kind === 'paragraph' || b.kind === 'quote' ? [b.children] : [];
    return lines.flatMap((l) => {
      const says = words(l).replace(/\s+/g, ' ').replace(/\s+([.,;:])/g, '$1').trim();
      return times(l).map((at) => ({ at, says }));
    });
  });
}

export function shortVersion(segments: Segment[], summary: string | null, decisions: DecisionTime[], length: number | null): Clip[] {
  const lines = segments.filter((s): s is Segment & { start: number } => s.start != null).sort((a, b) => a.start - b.start);
  const end = length ?? lines[lines.length - 1]?.end ?? 0;
  const moments = cited(summary);
  for (const d of decisions) if (!moments.some((m) => Math.abs(m.at - d.at) < 2)) moments.push({ at: d.at, says: d.text });
  const clips = moments
    .filter((m) => m.at < end)
    .map((m) => {
      // Times are written in whole seconds, so a line may begin just after its time
      let i = -1;
      while (i + 1 < lines.length && lines[i + 1].start < m.at + 1) i += 1;
      const line = lines[i];
      const from = Math.max(0, (line && m.at - line.start <= INSIDE ? line.start : m.at) - LEAD);
      let to = line?.end ?? lines[i + 1]?.start ?? m.at + LEAST;
      while (to - from < LEAST && i + 1 < lines.length) {
        i += 1;
        to = Math.max(to, lines[i].end ?? lines[i].start + LEAST);
      }
      return { from, to: Math.min(Math.max(to, from + LEAST), from + MOST, end), says: m.says ? [m.says] : [] };
    })
    .filter((c) => c.to > c.from)
    .sort((a, b) => a.from - b.from);
  const out: Clip[] = [];
  for (const c of clips) {
    const last = out[out.length - 1];
    if (last && c.from <= last.to + NEAR) {
      last.to = Math.max(last.to, c.to);
      last.says.push(...c.says.filter((s) => !last.says.includes(s)));
    } else out.push(c);
  }
  return out;
}

export const clipsLength = (clips: Clip[]) => clips.reduce((sum, c) => sum + c.to - c.from, 0);

/** Worth offering: something is cited, and it saves real time */
export const isShort = (clips: Clip[], length: number | null) => clips.length > 0 && !!length && clipsLength(clips) < length * 0.6;

/** The clip playing at a moment, or the next one to go to; -1 after the last */
export function clipAt(clips: Clip[], t: number): number {
  return clips.findIndex((c) => t < c.to);
}

// ===== Speed =====

export const SPEEDS = [1, 1.25, 1.5, 2];
const SPEED_KEY = 'chatterleaf.listenSpeed';
export function readSpeed(): number {
  try {
    const n = Number(window.localStorage.getItem(SPEED_KEY));
    return SPEEDS.includes(n) ? n : 1;
  } catch {
    return 1;
  }
}
export function keepSpeed(n: number) {
  try {
    window.localStorage.setItem(SPEED_KEY, String(n));
  } catch {
    // This time only
  }
}

// Meetings as a whole (plan AE6): plain functions for the sidebar and the meeting page, kept here
// so bun can test them: default names, meetings made by New meeting in this window, the sidebar's
// width and the meeting page's split (both kept on this computer), the transcript read as
// paragraphs, the divider of a continued part, and the audio's state in words.

import { speakerLabel } from './format';
import type { AudioView, Part, Segment } from './types';

type Store = Pick<Storage, 'getItem' | 'setItem'>;
const local = (): Store | null => (typeof window === 'undefined' ? null : window.localStorage);
const session = (): Store | null => (typeof window === 'undefined' ? null : window.sessionStorage);

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
const two = (n: number) => String(n).padStart(2, '0');

/** "Meeting, 2 Nov 2026 14:05": the earlier app's default name, which an automatic name replaces */
export function defaultMeetingTitle(now = new Date()): string {
  return `Meeting, ${now.getDate()} ${MONTHS[now.getMonth()]} ${now.getFullYear()} ${two(now.getHours())}:${two(now.getMinutes())}`;
}

// ===== Meetings made by New meeting in this window, until something is in them =====

export const FRESH_KEY = 'chatterleaf.freshMeetings';

function readFresh(store: Store | null): Record<string, string> {
  try {
    const v = JSON.parse(store?.getItem(FRESH_KEY) ?? '{}');
    return v && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, string>) : {};
  } catch {
    return {};
  }
}

/** Remembers a meeting New meeting made, with its default name */
export function markFresh(id: string, title: string, store: Store | null = session()) {
  try {
    store?.setItem(FRESH_KEY, JSON.stringify({ ...readFresh(store), [id]: title }));
  } catch {
    // Kept for this page only
  }
}

/** The default name of a meeting New meeting made here, or null for any other meeting */
export function freshTitle(id: string, store: Store | null = session()): string | null {
  return readFresh(store)[id] ?? null;
}

/** Forgets it: recorded into, deleted, or tidied away */
export function forgetFresh(id: string, store: Store | null = session()) {
  const all = readFresh(store);
  if (!(id in all)) return;
  delete all[id];
  try {
    store?.setItem(FRESH_KEY, JSON.stringify(all));
  } catch {
    // Nothing to forget then
  }
}

/** How long after leaving an empty new meeting it is tidied away (coming back in time keeps it) */
export const DISCARD_AFTER_MS = 2000;

// ===== A width or share kept on this computer, within bounds =====

export type Bounds = { key: string; least: number; most: number; start: number; step: number };

/** The sidebar's width in pixels (the earlier app's 192 to 480, by 16) */
export const SIDEBAR: Bounds = { key: 'chatterleaf.sidebarWidth', least: 192, most: 480, start: 236, step: 16 };
/** Set while the sidebar is folded to its icons (parity, Navigation) */
export const SIDEBAR_FOLDED_KEY = 'chatterleaf.sidebarFolded';
/** The transcript's share of a saved meeting's columns, in percent */
export const SPLIT: Bounds = { key: 'chatterleaf.meeting.transcriptShare', least: 20, most: 80, start: 48, step: 5 };
export const TRANSCRIPT_HIDDEN_KEY = 'chatterleaf.meeting.transcriptHidden';

export function clamp(b: Bounds, n: number): number {
  if (!Number.isFinite(n)) return b.start;
  return Math.round(Math.min(b.most, Math.max(b.least, n)));
}

export function readKept(b: Bounds, store: Store | null = local()): number {
  try {
    const v = store?.getItem(b.key);
    return v == null ? b.start : clamp(b, Number(v));
  } catch {
    return b.start;
  }
}

export function keep(b: Bounds, n: number, store: Store | null = local()) {
  try {
    store?.setItem(b.key, String(clamp(b, n)));
  } catch {
    // Kept for this window only
  }
}

/** The value after a key press (arrows step, Home and End go to the ends), or null for other keys */
export function forKey(b: Bounds, n: number, key: string): number | null {
  switch (key) {
    case 'ArrowLeft':
      return clamp(b, n - b.step);
    case 'ArrowRight':
      return clamp(b, n + b.step);
    case 'Home':
      return b.least;
    case 'End':
      return b.most;
    default:
      return null;
  }
}

export function readFlag(key: string, store: Store | null = local()): boolean {
  try {
    return store?.getItem(key) === '1';
  } catch {
    return false;
  }
}

export function keepFlag(key: string, on: boolean, store: Store | null = local()) {
  try {
    store?.setItem(key, on ? '1' : '0');
  } catch {
    // Kept for this window only
  }
}

// ===== The transcript as paragraphs =====

/** A pause longer than this, or another speaker, starts a new paragraph (the earlier app's) */
export const PAUSE_S = 2.5;
/** A paragraph never runs longer than this, nor holds more characters than the next */
export const SPAN_S = 60;
export const MOST_CHARS = 700;

export type ParagraphOf = {
  /** The first line's start */
  start: number | null;
  speaker: string | null;
  lines: Segment[];
  /** A continued part starts here: its divider goes above the paragraph */
  part: Part | null;
};

/** The part that starts at each line: the first line at or after the part's start */
export function partStarts(segments: Segment[], parts: Part[]): Map<string, Part> {
  const at = new Map<string, Part>();
  for (const p of parts) {
    const i = segments.findIndex((s, n) => (s.start ?? 0) >= p.offset_s - 0.001 && (n === 0 || (segments[n - 1].start ?? 0) < p.offset_s - 0.001));
    if (i >= 0 && !at.has(segments[i].id)) at.set(segments[i].id, p);
  }
  return at;
}

/** Lines of one speaker with short pauses read as one paragraph; each line stays its own */
export function readingParagraphs(segments: Segment[], parts: Part[] = []): ParagraphOf[] {
  const starts = partStarts(segments, parts);
  const out: (ParagraphOf & { end: number | null; chars: number })[] = [];
  for (const s of segments) {
    const speaker = speakerLabel(s);
    const last = out[out.length - 1];
    const part = starts.get(s.id) ?? null;
    const prev = last?.lines[last.lines.length - 1];
    const gap = prev && s.start != null ? s.start - (prev.end ?? prev.start ?? s.start) : null;
    const chars = s.text.trim().length;
    const joins =
      last &&
      !part &&
      last.speaker === speaker &&
      gap !== null &&
      gap <= PAUSE_S &&
      (last.start === null || (s.end ?? s.start ?? 0) - last.start <= SPAN_S) &&
      last.chars + 1 + chars <= MOST_CHARS;
    if (joins) {
      last.lines.push(s);
      last.end = s.end ?? s.start;
      last.chars += 1 + chars;
    } else {
      out.push({ start: s.start, speaker, lines: [s], part, end: s.end ?? s.start, chars });
    }
  }
  return out.map(({ start, speaker, lines, part }) => ({ start, speaker, lines, part }));
}

/** "Continued at 14:05" on the meeting's own day, "Continued 1 Dec, 14:05" on another,
 *  with the year when that differs too */
export function continuedLabel(startedAt: string | null, meetingAt: string | null, timeZone?: string): string {
  const d = startedAt ? new Date(startedAt) : null;
  if (!d || Number.isNaN(d.getTime())) return 'Continued';
  const parts = (x: Date) => {
    const f = new Intl.DateTimeFormat('en-GB', { year: 'numeric', month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit', hour12: false, timeZone }).formatToParts(x);
    const get = (t: string) => f.find((p) => p.type === t)?.value ?? '';
    return { y: get('year'), m: get('month'), d: get('day'), time: `${get('hour')}:${get('minute')}` };
  };
  const p = parts(d);
  const m = meetingAt ? new Date(meetingAt) : null;
  const q = m && !Number.isNaN(m.getTime()) ? parts(m) : null;
  if (q && q.y === p.y && q.m === p.m && q.d === p.d) return `Continued at ${p.time}`;
  const year = q && q.y === p.y ? '' : ` ${p.y}`;
  return `Continued ${p.d} ${p.m}${year}, ${p.time}`;
}

// ===== The audio in words =====

function day(iso: string | null, timeZone?: string): string | null {
  const d = iso ? new Date(iso) : null;
  if (!d || Number.isNaN(d.getTime())) return null;
  return d.toLocaleDateString('en-GB', { day: 'numeric', month: 'short', timeZone });
}

/** "Audio kept", "Audio kept until 8 Jan", "Audio deletion pending", "Audio deleted on 8 Nov",
 *  "No audio saved"; null when there is nothing to say (no recording yet) */
export function audioWords(a: AudioView | null, now = new Date(), timeZone?: string): string | null {
  if (!a) return null;
  if (!a.has_folder && a.state === 'none') return null;
  if (a.mode === 'transcript_only' || a.state === 'none') return 'No audio saved';
  if (a.state === 'deleted') {
    const on = day(a.deleted_at, timeZone);
    return on ? `Audio deleted on ${on}` : 'Audio deleted';
  }
  if (a.expires_at && a.retention !== 'keep') {
    if (new Date(a.expires_at).getTime() <= now.getTime()) return 'Audio deletion pending';
    const until = day(a.expires_at, timeZone);
    return until ? `Audio kept until ${until}` : 'Audio kept';
  }
  return 'Audio kept';
}

/** What Delete audio now did, said to the person */
export const AUDIO_DELETED: Record<string, string> = {
  deleted: 'Audio deleted. The transcript, notes and summary stay.',
  waiting: 'Not deleted: a file is in use, or its drive is not attached. Close the program using it and try again.',
  shared: 'Not deleted: another meeting uses the same recording folder.',
  outside: 'Not deleted: the recording is outside your recordings folder.',
  missing: 'The recording folder is not there any more, so there was no audio to delete.',
  unfinished: 'Not deleted: this recording is not finished or was never put back together. Its pieces may be its only sound.',
};

// ===== Work on a meeting that must finish before an empty new meeting is tidied away =====

const unsavedNotes = new Set<string>();
const startingInto = new Set<string>();

/** My notes typed and not yet saved here (or a save that failed): never tidied away */
export function markNotesUnsaved(meetingId: string, unsaved: boolean) {
  if (unsaved) unsavedNotes.add(meetingId);
  else unsavedNotes.delete(meetingId);
}

/** A recording being started into this meeting */
export function markStartingInto(meetingId: string, starting: boolean) {
  if (starting) startingInto.add(meetingId);
  else startingInto.delete(meetingId);
}

/** True while the meeting must be kept whatever it looks like in the library */
export function meetingInUse(meetingId: string): boolean {
  return unsavedNotes.has(meetingId) || startingInto.has(meetingId);
}

/** True when the words stand on their own somewhere in the text (case sensitive), near enough to
 * the core's own rule to say whether offering "Replace everywhere" is worth it */
export function holdsWords(text: string, words: string): boolean {
  if (!words.trim()) return false;
  const letter = /[\p{L}\p{N}_]/u;
  for (let at = text.indexOf(words); at >= 0; at = text.indexOf(words, at + 1)) {
    const before = text[at - 1] ?? ' ';
    const after = text[at + words.length] ?? ' ';
    if (!(letter.test(before) && letter.test(words[0])) && !(letter.test(after) && letter.test(words[words.length - 1]))) return true;
  }
  return false;
}

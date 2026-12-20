// Words and numbers for the screen: dates, clock times, lengths and speakers.

import type { Segment } from './types';

type Zone = { locale?: string; timeZone?: string };

function date(iso: string | null): Date | null {
  if (!iso) return null;
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? null : d;
}

/** "Mar 14" this year, "Mar 14, 2025" in another year; empty when unknown */
export function shortDate(iso: string | null, now = new Date(), { locale, timeZone }: Zone = {}): string {
  const d = date(iso);
  if (!d) return '';
  const year = (x: Date) => new Intl.DateTimeFormat('en-US', { year: 'numeric', timeZone }).format(x);
  const sameYear = year(d) === year(now);
  return d.toLocaleDateString(locale, { month: 'short', day: 'numeric', ...(sameYear ? {} : { year: 'numeric' }), timeZone });
}

/** "Saturday, March 14, 2026 at 10:00 AM"; empty when unknown */
export function longDate(iso: string | null, { locale, timeZone }: Zone = {}): string {
  const d = date(iso);
  if (!d) return '';
  const day = d.toLocaleDateString(locale, { weekday: 'long', month: 'long', day: 'numeric', year: 'numeric', timeZone });
  const time = d.toLocaleTimeString(locale, { hour: 'numeric', minute: '2-digit', timeZone });
  return `${day}, ${time}`;
}

/** Seconds as m:ss, or h:mm:ss past an hour */
export function clock(seconds: number | null): string {
  const s = Math.max(0, Math.floor(seconds ?? 0));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const ss = String(s % 60).padStart(2, '0');
  return h > 0 ? `${h}:${String(m).padStart(2, '0')}:${ss}` : `${m}:${ss}`;
}

/** Who said a line: the person, else "Speaker 2" for a slot, else the audio source */
export function speakerLabel(segment: Pick<Segment, 'speaker_key' | 'speaker_name'>): string | null {
  if (segment.speaker_name) return segment.speaker_name;
  const key = segment.speaker_key?.trim();
  if (!key) return null;
  const slot = /^S(\d+)$/.exec(key);
  if (slot && Number(slot[1]) > 0) return `Speaker ${Number(slot[1])}`;
  if (key === 'mic') return 'Microphone';
  if (key === 'system') return 'System';
  return key;
}

/** Which of the eight speaker colours a line gets (1 to 8) */
export function speakerColour(key: string | null): number {
  if (!key) return 1;
  const slot = /^S(\d+)$/.exec(key);
  if (slot) return ((Number(slot[1]) - 1) % 8 + 8) % 8 + 1;
  if (key === 'mic') return 1;
  if (key === 'system') return 2;
  let h = 0;
  for (const ch of key) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
  return (h % 8) + 1;
}

/** "32 min", "1 h 5 min", "under a minute"; empty when unknown */
export function length(seconds: number | null): string {
  if (seconds == null || !Number.isFinite(seconds) || seconds <= 0) return '';
  const minutes = Math.round(seconds / 60);
  if (minutes < 1) return 'under a minute';
  if (minutes < 60) return `${minutes} min`;
  const h = Math.floor(minutes / 60);
  const m = minutes % 60;
  return m ? `${h} h ${m} min` : `${h} h`;
}

/** "Thursday, November 12", with the year when it is not this year; empty when unknown */
export function dayDate(iso: string | null, now = new Date(), { locale, timeZone }: Zone = {}): string {
  const d = date(iso);
  if (!d) return '';
  const year = (x: Date) => new Intl.DateTimeFormat('en-US', { year: 'numeric', timeZone }).format(x);
  const sameYear = year(d) === year(now);
  return d.toLocaleDateString(locale, { weekday: 'long', month: 'long', day: 'numeric', ...(sameYear ? {} : { year: 'numeric' }), timeZone });
}

/** Who spoke when: one stretch per line with a known start, as shares of the whole length */
export type Stretch = { id: string; from: number; to: number; colour: number; label: string | null };

export function stretches(segments: Segment[], total: number | null): Stretch[] {
  if (!total || total <= 0) return [];
  return segments
    .filter((s) => s.start != null)
    .map((s) => {
      const from = Math.min(Math.max(s.start! / total, 0), 1);
      const to = Math.min(Math.max((s.end ?? s.start!) / total, from), 1);
      return { id: s.id, from, to, colour: speakerColour(s.speaker_key), label: speakerLabel(s) };
    });
}

/** The line being spoken at a share of the meeting (0 to 1): the last one started by then */
export function lineAt(segments: Segment[], total: number, share: number): Segment | null {
  const t = share * total;
  let found: Segment | null = null;
  for (const s of segments) if (s.start != null && s.start <= t) found = s;
  return found ?? segments[0] ?? null;
}

/** "31 MB", "652 MB", "1.5 GB" (decimal units, as download sizes are usually given) */
export function size(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 MB';
  const mb = bytes / 1e6;
  if (mb < 1) return 'under 1 MB';
  if (mb < 1000) return `${Math.round(mb)} MB`;
  const gb = mb / 1000;
  return `${gb < 10 ? gb.toFixed(1) : Math.round(gb)} GB`;
}

/** "25 European languages", "English only", "about 100 languages" */
export function languageReach(codes: string[] | null): string {
  if (codes === null) return 'about 100 languages';
  if (codes.length === 1 && codes[0] === 'en') return 'English only';
  return `${codes.length} European languages`;
}

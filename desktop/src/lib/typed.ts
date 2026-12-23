// Meetings that are only typed (desktop/src-tauri/src/typed.rs): who was there, and the two marks a
// line of the notes can carry: something someone took on, and a decision. The marks are plain
// words in the note; the core reads them for Promises and Before you meet.

import { invoke } from '@tauri-apps/api/core';
import type { Speaker } from './speakers';

export const addAttendee = (meetingId: string, name: string) => invoke<Speaker[]>('attendee_add', { meetingId, name });
export const removeAttendee = (meetingId: string, key: string) => invoke<Speaker[]>('attendee_remove', { meetingId, key });
/** Ticks the box of that line in the meeting's notes */
export const tickNote = (meetingId: string, line: string, done: boolean) => invoke<void>('note_tick', { meetingId, line, done });

/** Who was there, once each, by name */
export function whoWasThere(all: Speaker[]): { key: string; name: string; spoke: boolean }[] {
  const out = new Map<string, { key: string; name: string; spoke: boolean }>();
  for (const s of all) {
    if (!s.name) continue;
    const had = out.get(s.person_id ?? s.name);
    if (!had || (s.lines > 0 && !had.spoke)) out.set(s.person_id ?? s.name, { key: s.key, name: s.name, spoke: s.lines > 0 });
  }
  return [...out.values()];
}

const MARK = /^(\s*)(?:[-*+] )?(?:\[[ xX]?\] ?|(?:decision|decided): ?)?/i;

/** Marks the line the cursor is on, keeping its words. `who` is null for a decision, '' for a
 *  promise with nobody named yet. The cursor goes to the end of the line. */
export function markLine(text: string, at: number, who: string | null): { text: string; at: number } {
  const from = text.lastIndexOf('\n', at - 1) + 1;
  const end = text.indexOf('\n', at);
  const to = end < 0 ? text.length : end;
  const line = text.slice(from, to);
  const [mark, space] = line.match(MARK)!;
  const words = line.slice(mark.length);
  const next = `${space}- ${who === null ? 'Decision: ' : who ? `[ ] ${who}: ` : '[ ] '}${words}`;
  return { text: text.slice(0, from) + next + text.slice(to), at: from + next.length };
}

// ===== When it is due =====

const DAYS = ['sun', 'mon', 'tue', 'wed', 'thu', 'fri', 'sat'];
const DAY_WORD = /^(sun|mon|tues?|wed(nes)?|thu(rs?)?|fri|sat(ur)?)(day)?$/;
const MONTHS = ['jan', 'feb', 'mar', 'apr', 'may', 'jun', 'jul', 'aug', 'sep', 'oct', 'nov', 'dec'];
const LONG_AGO = 60 * 86_400_000;

/** The day a promise is due, reckoned from its meeting ("Friday" is the first one after it), or
 *  null when the words do not name one day for certain */
export function dueDay(due: string | null, met: string | null): Date | null {
  if (!due || !met || Number.isNaN(Date.parse(met))) return null;
  const from = new Date(met);
  from.setHours(0, 0, 0, 0);
  const plus = (n: number) => new Date(from.getFullYear(), from.getMonth(), from.getDate() + n);
  const words = due.toLowerCase().replace(/[.,]/g, ' ').replace(/\b(\d{1,2})(st|nd|rd|th)\b/g, '$1').trim().split(/\s+/).filter((w) => w !== 'on' && w !== 'by' && w !== 'of');
  if (words.length === 1) {
    if (['today', 'tonight', 'eod'].includes(words[0])) return plus(0);
    if (words[0] === 'tomorrow') return plus(1);
    if (DAY_WORD.test(words[0])) return plus((DAYS.indexOf(words[0].slice(0, 3)) - from.getDay() + 7) % 7 || 7);
    const iso = words[0].match(/^(\d{4})-(\d{2})-(\d{2})$/);
    return iso ? real(Number(iso[1]), Number(iso[2]) - 1, Number(iso[3])) : null;
  }
  const rest = DAY_WORD.test(words[0]) ? words.slice(1) : words;
  if (rest.length < 2 || rest.length > 3) return null;
  const n = rest.findIndex((w) => /^\d{1,2}$/.test(w));
  const month = n === 0 || n === 1 ? MONTHS.findIndex((m) => new RegExp(`^${m}[a-z]*$`).test(rest[1 - n])) : -1;
  if (month < 0) return null;
  if (rest.length === 3) return /^\d{4}$/.test(rest[2]) ? real(Number(rest[2]), month, Number(rest[n])) : null;
  const day = real(from.getFullYear(), month, Number(rest[n]));
  // "5 January", said in December
  return day && from.getTime() - day.getTime() > LONG_AGO ? real(from.getFullYear() + 1, month, Number(rest[n])) : day;
}

/** That day, unless there is none (31 June) */
function real(y: number, m: number, d: number): Date | null {
  const day = new Date(y, m, d);
  return day.getMonth() === m && day.getDate() === d ? day : null;
}

export const isOverdue = (due: string | null, met: string | null, now = new Date()) => {
  const day = dueDay(due, met);
  return !!day && day < new Date(now.getFullYear(), now.getMonth(), now.getDate());
};

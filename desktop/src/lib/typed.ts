// Meetings that are only typed (desktop/src-tauri/src/typed.rs): who was there, and the two marks a
// line of the notes can carry: something someone took on, and a decision. The marks are plain
// words in the note; the core reads them for Promises and Before you meet.

import { invoke } from '@tauri-apps/api/core';
import type { Speaker } from './speakers';

export const addAttendee = (meetingId: string, name: string) => invoke<Speaker[]>('attendee_add', { meetingId, name });
export const removeAttendee = (meetingId: string, key: string) => invoke<Speaker[]>('attendee_remove', { meetingId, key });
/** Ticks the box of that line in the meeting's notes */
export const tickNote = (meetingId: string, line: string, nth: number, done: boolean) => invoke<void>('note_tick', { meetingId, line, nth, done });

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

/** The names in what was typed: "Priya, Tom and Lou" is three, unless one person is called so */
export function namesIn(typed: string, known: string[] = []): string[] {
  const whole = typed.trim();
  if (known.some((n) => n.toLowerCase() === whole.toLowerCase())) return [whole];
  return whole.split(/[,;]|\s+(?:and|&)\s+/i).map((n) => n.replace(/^(?:and|&)\s+/i, '').trim()).filter(Boolean);
}

/** The keyboard goes to My notes */
export const toNotes = () => void requestAnimationFrame(() => document.querySelector<HTMLTextAreaElement>('[data-my-notes] textarea')?.focus());

/** How notes begin, to tell unnamed meetings apart (as `first_words` in the core) */
export function firstWords(markdown: string): string | null {
  for (const line of markdown.split('\n')) {
    const words = line.replace(/^\s*(?:[-*+] |#+ |\d+\. )?(?:\\?\[[ xX]?\\?\] )?/, '').replace(/\\(?=[^\p{L}\p{N}\s])|\*\*|~~|`/gu, '').trim();
    if (/^\[image/i.test(words) || !/[\p{L}\p{N}]/u.test(words)) continue;
    const chars = [...words];
    return chars.length > 60 ? `${chars.slice(0, 60).join('').trimEnd()}\u2026` : words;
  }
  return null;
}

const escaped = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

export type Sounds = { from: number; to: number; who: string; words: string; line: string };

/** The last line that reads like something someone took on ("Tom to ring the Hales by Thursday",
 *  "I'll send it") and is not marked. `typing` is where the cursor is, whose line is not done yet. */
export function soundsPromised(text: string, people: string[], typing: number | null, no: Set<string>): Sounds | null {
  const names = new Map<string, string>();
  for (const n of people) {
    const first = n.split(' ')[0].toLowerCase();
    names.set(n.toLowerCase(), n);
    if (people.filter((o) => o.split(' ')[0].toLowerCase() === first).length === 1) names.set(first, n);
  }
  const who = [...names.keys()].sort((a, b) => b.length - a.length).map(escaped).join('|');
  const said = new RegExp(`^\\s*(?:[-*+] )?(?:(i[\u2019']ll|i will|i need to|i have to)|(${who || '(?!)'}) (?:to|will|needs to|has to)) (?!not |be |have )(\\S.*)$`, 'iu');
  let found: Sounds | null = null;
  let from = 0;
  for (const line of text.split('\n')) {
    const to = from + line.length;
    const m = typing != null && typing >= from && typing <= to ? null : said.exec(line);
    if (m && !no.has(line)) found = { from, to, who: m[1] ? 'me' : names.get(m[2].toLowerCase())!, words: m[3], line };
    from = to + 1;
  }
  return found;
}

const MARK = /^(\s*)(?:[-*+] )?(?:(\[[ xX]?\]) ?|(decision|decided): ?)?/i;

/** Marks the line the cursor is on, keeping its words. `who` is null for a decision, '' for a
 *  promise with nobody named yet. A name the line had before (one of `people`) gives way, a
 *  tick stays, and a picture's line is left alone. Marked the same way again, it is plain. The cursor goes to the end of the line. */
export function markLine(text: string, at: number, who: string | null, people: string[] = []): { text: string; at: number } {
  const from = text.lastIndexOf('\n', at - 1) + 1;
  const end = text.indexOf('\n', at);
  const to = end < 0 ? text.length : end;
  const line = text.slice(from, to);
  if (/^\s*\[image/i.test(line)) return { text, at };
  const [mark, space, box, decided] = line.match(MARK)!;
  let words = line.slice(mark.length);
  const colon = words.indexOf(':');
  const had = words.slice(0, colon).replace(/\*\*/g, '').trim().toLowerCase();
  const owned = !!box && colon > 0 && ['me', ...people].some((n) => n.toLowerCase() === had);
  if (owned) words = words.slice(colon + 1).replace(/^\*\*/, '').trimStart();
  const again = who === null ? !!decided : owned && had === who.toLowerCase();
  const tick = box && /x/i.test(box) ? '[x]' : '[ ]';
  const next = again ? space + words : `${space}- ${who === null ? 'Decision: ' : who ? `${tick} ${who}: ` : `${tick} `}${words}`;
  return { text: text.slice(0, from) + next + text.slice(to), at: from + next.length };
}

// ===== Tick boxes on the notes page =====

/** What stands for a box at a line's start, as the core reads it (`boxed` in typed.rs) */
const BOX = /^(\s*)((?:[-*+]\s+)?\[([ xX]?)\]\s)/;

/** A line that has a box: where the line, its mark and its words begin, and where it ends */
export type Box = { line: number; mark: number; words: number; end: number; done: boolean };

const boxFrom = (text: string, line: number, end: number): Box | null => {
  const m = BOX.exec(text.slice(line, end));
  return m && { line, mark: line + m[1].length, words: line + m[0].length, end, done: /x/i.test(m[3]) };
};

/** The box of the line at `at`, if it has one */
export function boxAt(text: string, at: number): Box | null {
  const end = text.indexOf('\n', at);
  return boxFrom(text, at > 0 ? text.lastIndexOf('\n', at - 1) + 1 : 0, end < 0 ? text.length : end);
}

/** Every box in the notes, in order */
export function boxesIn(text: string): Box[] {
  const out: Box[] = [];
  let line = 0;
  for (const words of text.split('\n')) {
    const box = boxFrom(text, line, line + words.length);
    if (box) out.push(box);
    line += words.length + 1;
  }
  return out;
}

/** The notes with that box ticked, or not any more */
export function tickBox(text: string, box: Box): string {
  const open = text.indexOf('[', box.mark) + 1;
  return `${text.slice(0, open)}${box.done ? ' ' : 'x'}${text.slice(text.indexOf(']', open))}`;
}

/** Where the cursor goes when it lands in a box's mark, which counts as one piece: to the words,
 *  or, coming back from them, to the end of the line above. Null when it is fine where it is. */
export function pastBox(text: string, at: number, was: number | null): number | null {
  const box = boxAt(text, at);
  if (!box || at >= box.words) return null;
  return was === box.words && box.line > 0 ? box.line - 1 : box.words;
}

/** What a key does at a box's edge, or null when it does what it always does. Backspace before the
 *  words takes the box off; Enter there makes a line above, or takes an empty box off; Delete at
 *  the end of the line above joins the words without their box. */
export function boxKey(text: string, at: number, key: string): { text: string; at: number } | null {
  if (key === 'Delete') {
    const next = text[at] === '\n' ? boxAt(text, at + 1) : null;
    return next && { text: text.slice(0, at) + text.slice(next.words), at };
  }
  const box = key === 'Backspace' || key === 'Enter' ? boxAt(text, at) : null;
  if (!box || at !== box.words) return null;
  if (key === 'Enter' && box.words < box.end) return { text: `${text.slice(0, box.line)}\n${text.slice(box.line)}`, at: at + 1 };
  return { text: text.slice(0, box.mark) + text.slice(box.words), at: box.mark };
}

// ===== When it is due =====

const DAYS = ['sun', 'mon', 'tue', 'wed', 'thu', 'fri', 'sat'];
const DAY_WORD = /^(sun|mon|tues?|wed(nes)?|thu(rs?)?|fri|sat(ur)?)(day)?$/;
const MONTHS = ['january', 'february', 'march', 'april', 'may', 'june', 'july', 'august', 'september', 'october', 'november', 'december'];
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
  const month = n === 0 || n === 1 ? MONTHS.findIndex((m) => rest[1 - n] === m || rest[1 - n] === m.slice(0, 3) || (m === 'september' && rest[1 - n] === 'sept')) : -1;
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

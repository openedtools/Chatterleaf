// How the sidebar's list names and dates a meeting (parity, Rows). Only the list reads this way:
// the names saved in the library stay as they are.
//
// * A default name ("Meeting, 3 Nov 2026 14:05") says only when, which stands beside it anyway,
//   so the list shows how its notes begin, or what it is: New meeting, New recording or Thoughts.
// * The meeting's own day in front of its name ("2026-11-03 Budget review") is left out for the
//   same reason. Another day there says something, and stays.
// * The date is short: the time for today, "Dec 16" this year, "12.16.25" before that.

import type { MeetingRow } from './types';

type Zone = { locale?: string; timeZone?: string };

const MONTHS = ['jan', 'feb', 'mar', 'apr', 'may', 'jun', 'jul', 'aug', 'sep', 'oct', 'nov', 'dec'];

/** The recorder's names: "Meeting 03_11_26_14_05_09" (day first) and "Meeting 2026-11-03_14-05-09" */
const UNDERSCORED = /^Meeting (\d{2})_(\d{2})_(\d{2})_(\d{2})_(\d{2})_(\d{2})$/;
const DASHED = /^Meeting (\d{4})-(\d{2})-(\d{2})_(\d{2})-(\d{2})-(\d{2})$/;
/** Notes first, the iPhone's recordings and recordings of thoughts: "Meeting, 3 Nov 2026 14:05" */
const WORDED = /^(Meeting|Recording|Thoughts), (\d{1,2}) ([A-Za-z]{3}) (\d{4}),? (\d{1,2}):(\d{2})$/;

type DefaultName = { kind: 'New meeting' | 'New recording' | 'Thoughts'; at: Date | null };

/** What a default name says, or null for a name someone gave */
export function defaultName(title: string): DefaultName | null {
  const name = title.trim();
  if (!name) return { kind: 'New meeting', at: null };
  const at = (y: number, mo: number, d: number, h: number, mi: number) => {
    const date = new Date(y, mo - 1, d, h, mi);
    return Number.isNaN(date.getTime()) ? null : date;
  };
  const u = UNDERSCORED.exec(name)?.slice(1).map(Number);
  if (u) return { kind: 'New meeting', at: at(2000 + u[2], u[1], u[0], u[3], u[4]) };
  const d = DASHED.exec(name)?.slice(1).map(Number);
  if (d) return { kind: 'New meeting', at: at(d[0], d[1], d[2], d[3], d[4]) };
  const w = WORDED.exec(name);
  const month = w ? MONTHS.indexOf(w[3].toLowerCase()) + 1 : 0;
  if (!w || !month) return null;
  const kind = w[1] === 'Meeting' ? 'New meeting' : w[1] === 'Recording' ? 'New recording' : 'Thoughts';
  return { kind, at: at(Number(w[4]), month, Number(w[2]), Number(w[5]), Number(w[6])) };
}

function numbers(d: Date, timeZone?: string) {
  const parts = new Intl.DateTimeFormat('en-US', { year: 'numeric', month: '2-digit', day: '2-digit', timeZone }).formatToParts(d);
  const get = (type: string) => parts.find((p) => p.type === type)?.value ?? '';
  return { year: get('year'), month: get('month'), day: get('day') };
}

/** The time today, "Dec 16" this year, "12.16.25" before */
export function listDate(at: Date | null, now = new Date(), { locale, timeZone }: Zone = {}): string {
  if (!at || Number.isNaN(at.getTime())) return '';
  const [then, today] = [numbers(at, timeZone), numbers(now, timeZone)];
  if (then.year !== today.year) return `${then.month}.${then.day}.${then.year.slice(-2)}`;
  if (then.month === today.month && then.day === today.day) return at.toLocaleTimeString(locale, { hour: 'numeric', minute: '2-digit', timeZone });
  return at.toLocaleDateString(locale, { month: 'short', day: 'numeric', timeZone });
}

/** The name without the meeting's own day in front of it */
function withoutOwnDay(title: string, at: Date | null, timeZone?: string): string {
  const m = /^(\d{4})-(\d{2})-(\d{2})(?:\s+(?:[-\u2013:]\s+)?|:\s+)(\S.*)$/.exec(title);
  if (!m || !at) return title;
  const own = numbers(at, timeZone);
  // "2026-11-03 to 2026-11-05": a span of days is a name of its own
  const span = /^(?:to|until|[-\u2013]|\d{4}-\d{2}-\d{2})(?:\s|$)/i.test(m[4]);
  return !span && m[1] === own.year && m[2] === own.month && m[3] === own.day ? m[4] : title;
}

/** A meeting's name and date as the list shows them */
export function listRow(row: Pick<MeetingRow, 'title' | 'created_at' | 'opening'>, now = new Date(), zone: Zone = {}): { name: string; when: string } {
  const saved = row.created_at ? new Date(row.created_at) : null;
  const at = saved && !Number.isNaN(saved.getTime()) ? saved : null;
  const unnamed = defaultName(row.title);
  if (!unnamed) {
    const title = row.title.trim();
    return { name: withoutOwnDay(title, at, zone.timeZone), when: listDate(at, now, zone) };
  }
  // Its own name knows when it began; the library knows when it was saved. Several unnamed
  // meetings of one day are told apart by their times.
  const began = unnamed.at ?? at;
  const when = listDate(began, now, zone);
  const time = began?.toLocaleTimeString(zone.locale, { hour: 'numeric', minute: '2-digit', timeZone: zone.timeZone });
  return { name: row.opening || unnamed.kind, when: !time || when === time ? when : `${when}, ${time}` };
}

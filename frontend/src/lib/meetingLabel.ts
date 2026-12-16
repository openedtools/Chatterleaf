// How a meeting is shown in a list: its topic first, and a short date beside it. Only the
// display changes here; the saved name is never touched.

/** The same default names as `is_default_title` in the backend's `summary/naming.rs`. */
const DEFAULT_TITLES: { pattern: RegExp; shown: string }[] = [
  { pattern: /^Meeting \d{2}_\d{2}_\d{2}_\d{2}_\d{2}_\d{2}$/, shown: 'New meeting' },
  { pattern: /^Meeting \d{4}-\d{2}-\d{2}_\d{2}-\d{2}-\d{2}$/, shown: 'New meeting' },
  { pattern: /^Meeting, \d{1,2} [A-Za-z]{3} \d{4} \d{2}:\d{2}$/, shown: 'New meeting' },
  { pattern: /^Recording, \d{1,2} [A-Za-z]{3} \d{4} \d{2}:\d{2}$/, shown: 'New recording' },
  { pattern: /^Thoughts, \d{1,2} [A-Za-z]{3} \d{4} \d{2}:\d{2}$/, shown: 'Thoughts' },
];

const two = (n: number) => String(n).padStart(2, '0');

function parse(createdAt: string | null | undefined): Date | null {
  if (!createdAt) return null;
  const d = new Date(createdAt);
  return Number.isNaN(d.getTime()) ? null : d;
}

/**
 * The name without what the date beside it already says: a default name, or the meeting's own
 * day in front. A different day in front is part of the name and stays. With no date to show,
 * the name stays whole.
 */
export function listTitle(title: string, createdAt?: string | null): string {
  const started = parse(createdAt);
  if (!started) return title;
  const known = DEFAULT_TITLES.find((d) => d.pattern.test(title.trim()));
  if (known) return known.shown;
  const day = `${started.getFullYear()}-${two(started.getMonth() + 1)}-${two(started.getDate())}`;
  if (!title.startsWith(`${day} `)) return title;
  return title.slice(day.length).trim() || title;
}

/** The time today, "Dec 16" this year, "12.16.25" before that. Empty when there is no date. */
export function shortDate(createdAt: string | null | undefined, now = new Date(), locale?: string): string {
  const d = parse(createdAt);
  if (!d) return '';
  if (d.toDateString() === now.toDateString()) return d.toLocaleTimeString(locale, { hour: 'numeric', minute: '2-digit' });
  if (d.getFullYear() === now.getFullYear()) return d.toLocaleDateString(locale, { month: 'short', day: 'numeric' });
  return new Intl.DateTimeFormat(locale, { year: '2-digit', month: '2-digit', day: '2-digit' })
    .formatToParts(d)
    .filter((p) => p.type !== 'literal')
    .map((p) => p.value)
    .join('.');
}

/** The whole date, for a tooltip. */
export function fullDate(createdAt: string | null | undefined, locale?: string): string {
  return parse(createdAt)?.toLocaleString(locale, { dateStyle: 'full', timeStyle: 'short' }) ?? '';
}

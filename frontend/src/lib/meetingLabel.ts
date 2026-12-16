// How a meeting is shown in a list: its topic first, and a short date beside it. Only the
// display changes here; the saved name is never touched.

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
const two = (n: number) => String(n).padStart(2, '0');
const valid = (d: Date | null): d is Date => !!d && !Number.isNaN(d.getTime());

export interface MeetingLabel {
  title: string;
  /** When the meeting was, for the date beside the name; null when it is not known */
  when: Date | null;
  /** The name says nothing about the meeting, so its time is always shown */
  unnamed: boolean;
}

/**
 * The start written in a default name (the same names as `is_default_title` in the backend's
 * `summary/naming.rs`). It is better than the stored time, which is when the recording was saved.
 */
function fromDefaultName(title: string, saved: Date | null): MeetingLabel | null {
  let m = /^Meeting (\d{2})_(\d{2})_(\d{2})_(\d{2})_(\d{2})_(\d{2})$/.exec(title);
  if (m) {
    const [d, mo, y, h, mi, s] = m.slice(1).map(Number);
    return { title: 'New meeting', when: new Date(2000 + y, mo - 1, d, h, mi, s), unnamed: true };
  }
  m = /^Meeting (\d{4})-(\d{2})-(\d{2})_(\d{2})-(\d{2})-(\d{2})$/.exec(title);
  if (m) {
    // Written in local time in one place and in UTC in another: the nearer to when it was saved
    const [y, mo, d, h, mi, s] = m.slice(1).map(Number);
    const local = new Date(y, mo - 1, d, h, mi, s);
    const utc = new Date(Date.UTC(y, mo - 1, d, h, mi, s));
    const gap = (x: Date) => Math.abs(x.getTime() - (saved ?? local).getTime());
    return { title: 'New meeting', when: gap(utc) < gap(local) ? utc : local, unnamed: true };
  }
  m = /^(Meeting|Recording|Thoughts), (\d{1,2}) ([A-Za-z]{3}) (\d{4}) (\d{2}):(\d{2})$/.exec(title);
  if (m && MONTHS.includes(m[3])) {
    const when = new Date(Number(m[4]), MONTHS.indexOf(m[3]), Number(m[2]), Number(m[5]), Number(m[6]));
    return { title: m[1] === 'Thoughts' ? 'Thoughts' : `New ${m[1].toLowerCase()}`, when, unnamed: true };
  }
  return null;
}

/**
 * The name without what the date beside it already says: a default name, or the meeting's own
 * day in front. Another day in front, or a span of days, is part of the name and stays.
 */
export function meetingLabel(title: string, createdAt?: string | null): MeetingLabel {
  const parsed = createdAt ? new Date(createdAt) : null;
  const saved = valid(parsed) ? parsed : null;
  const unnamed = fromDefaultName(title.trim(), saved);
  if (unnamed && valid(unnamed.when)) return unnamed;
  const whole = { title, when: saved, unnamed: false };
  if (!saved) return whole;
  const day = `${saved.getFullYear()}-${two(saved.getMonth() + 1)}-${two(saved.getDate())}`;
  if (!title.startsWith(`${day} `)) return whole;
  const rest = title.slice(day.length);
  if (/^\W*(to |until |and )?\W*\d{4}-\d{2}-\d{2}/i.test(rest)) return whole;
  return { ...whole, title: rest.replace(/^[ \-\u2013\u00b7,_.]+/, '').trim() || title };
}

/**
 * The time today, "Dec 16" this year, "12.16.25" before that. An unnamed meeting keeps its time
 * on other days too, so two from one day can be told apart. Empty when there is no date.
 */
export function shortDate({ when, unnamed }: Pick<MeetingLabel, 'when' | 'unnamed'>, now = new Date(), locale?: string): string {
  if (!when) return '';
  const time = when.toLocaleTimeString(locale, { hour: 'numeric', minute: '2-digit' });
  if (when.toDateString() === now.toDateString()) return time;
  const day = when.getFullYear() === now.getFullYear()
    ? when.toLocaleDateString(locale, { month: 'short', day: 'numeric' })
    : new Intl.DateTimeFormat(locale, { year: '2-digit', month: '2-digit', day: '2-digit' })
      .formatToParts(when)
      .filter((p) => p.type !== 'literal')
      .map((p) => p.value)
      .join('.');
  return unnamed ? `${day}, ${time}` : day;
}

/** The whole date, for a tooltip. */
export function fullDate(when: Date | null, locale?: string): string {
  return when?.toLocaleString(locale, { dateStyle: 'full', timeStyle: 'short' }) ?? '';
}

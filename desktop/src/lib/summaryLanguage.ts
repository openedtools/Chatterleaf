// The language summaries are written in (parity): each meeting's own by default ("Auto"), or one
// language for all of them from Settings, or one chosen on a meeting. A meeting's choice lives
// beside its recording; a meeting with no recording folder has it kept here, in the window. The
// names in storage are the earlier app's. Plain functions, tested with bun.

import { AUTO, LANGUAGES } from './languages';

export const DEFAULT_KEY = 'summaryLanguageDefault';
export const RECENTS_KEY = 'summaryLanguageRecents';
const HERE = 'summaryLanguageFallback:';
const RECENTS = 4;

type Store = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;
const local = (): Store | null => (typeof window === 'undefined' ? null : window.localStorage);
const known = (code: string | null | undefined): code is string => LANGUAGES.some((l) => l.code === code);

/** The language for every meeting without its own, or null for each meeting's own language */
export function defaultLanguage(store: Store | null = local()): string | null {
  const v = store?.getItem(DEFAULT_KEY);
  return known(v) ? v : null;
}

export function setDefaultLanguage(code: string | null, store: Store | null = local()): void {
  if (known(code)) store?.setItem(DEFAULT_KEY, code);
  else store?.removeItem(DEFAULT_KEY);
}

/** A meeting's choice kept in this window: a code, "auto", or null when there is none */
export function keptHere(meetingId: string, store: Store | null = local()): string | null {
  const v = store?.getItem(HERE + meetingId);
  return v === AUTO || known(v) ? v : null;
}

export function keepHere(meetingId: string, code: string | null, store: Store | null = local()): void {
  if (code === null) store?.removeItem(HERE + meetingId);
  else store?.setItem(HERE + meetingId, code);
}

/** What goes to the core with a request: it uses this when the meeting's folder has no choice */
export function languageToSend(meetingId: string, store: Store | null = local()): string | null {
  return keptHere(meetingId, store) ?? defaultLanguage(store);
}

/** The languages chosen lately, the latest first */
export function recentLanguages(store: Store | null = local()): string[] {
  try {
    const v: unknown = JSON.parse(store?.getItem(RECENTS_KEY) ?? '[]');
    return Array.isArray(v) ? v.filter((c): c is string => typeof c === 'string' && known(c)).slice(0, RECENTS) : [];
  } catch {
    return [];
  }
}

export function rememberLanguage(code: string, store: Store | null = local()): void {
  if (!known(code)) return;
  store?.setItem(RECENTS_KEY, JSON.stringify([code, ...recentLanguages(store).filter((c) => c !== code)].slice(0, RECENTS)));
}

const fold = (s: string) => s.toLocaleLowerCase().normalize('NFKD').replace(/[\u0300-\u036f]/g, '');

/** Languages whose name has a word starting with what was typed; recent ones first */
export function findLanguages(query: string, recents: string[] = []): { code: string; name: string }[] {
  const q = fold(query.trim());
  const found = LANGUAGES.filter((l) => !q || fold(l.name).startsWith(q) || l.code === q);
  const rank = (code: string) => (recents.includes(code) ? recents.indexOf(code) : recents.length);
  return [...found].sort((a, b) => rank(a.code) - rank(b.code) || a.name.localeCompare(b.name, 'en'));
}

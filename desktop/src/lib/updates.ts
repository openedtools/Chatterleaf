// Updates (plan AE6). Nothing is asked of the release address until the person presses "Check for
// updates", or, at most once a day when the app starts, when they turned the daily check on (off
// by default, spec F-UP-1). Nothing downloads or installs before they press "Install and restart".
// The choice and the time of the last check are kept in the window's storage under the earlier
// app's names, so a choice made there carries over.

export const AUTO_KEY = 'quire:auto-update-check';
export const LAST_KEY = 'quire:last-update-check';
export const DAY_MS = 24 * 60 * 60 * 1000;

type Store = Pick<Storage, 'getItem' | 'setItem'>;
const local = (): Store | null => (typeof window === 'undefined' ? null : window.localStorage);

/** Whether the daily check is on (off unless the person turned it on) */
export function readAutoCheck(store: Store | null = local()): boolean {
  try {
    return store?.getItem(AUTO_KEY) === 'true';
  } catch {
    return false;
  }
}

export function writeAutoCheck(on: boolean, store: Store | null = local()): void {
  try {
    store?.setItem(AUTO_KEY, on ? 'true' : 'false');
  } catch {
    // This visit only
  }
}

/** When the last check was, in milliseconds; null when never or unreadable */
export function lastChecked(store: Store | null = local()): number | null {
  try {
    const v = store?.getItem(LAST_KEY);
    if (v === null || v === undefined) return null;
    const n = Number(v);
    return Number.isFinite(n) ? n : null;
  } catch {
    return null;
  }
}

export function markChecked(now: number, store: Store | null = local()): void {
  try {
    store?.setItem(LAST_KEY, String(now));
  } catch {
    // This visit only
  }
}

/** A day has passed since the last check (or there was none, or the clock went back) */
export function dueForAutoCheck(last: number | null, now: number): boolean {
  return last === null || now - last >= DAY_MS || now < last;
}

/** Whether the app should check by itself now */
export function shouldCheckAtStart(store: Store | null, now: number): boolean {
  return readAutoCheck(store) && dueForAutoCheck(lastChecked(store), now);
}

/** What About says after a check */
export function checkWords(available: string | null): string {
  return available ? `Chatterleaf ${available} is out.` : 'You have the latest version.';
}

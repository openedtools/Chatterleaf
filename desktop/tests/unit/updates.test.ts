import { describe, expect, test } from 'bun:test';
import { AUTO_KEY, checkWords, DAY_MS, dueForAutoCheck, LAST_KEY, lastChecked, markChecked, readAutoCheck, shouldCheckAtStart, writeAutoCheck } from '../../src/lib/updates';

function store(start: Record<string, string> = {}) {
  const data = new Map(Object.entries(start));
  return { getItem: (k: string) => data.get(k) ?? null, setItem: (k: string, v: string) => void data.set(k, v), data };
}

describe('the daily update check', () => {
  test('is off until the person turns it on, and the choice is remembered', () => {
    const s = store();
    expect(readAutoCheck(s)).toBe(false);
    expect(shouldCheckAtStart(s, Date.now())).toBe(false);
    writeAutoCheck(true, s);
    expect(s.data.get(AUTO_KEY)).toBe('true');
    expect(readAutoCheck(s)).toBe(true);
    writeAutoCheck(false, s);
    expect(readAutoCheck(s)).toBe(false);
  });

  test("uses the earlier app's names, so its choice carries over", () => {
    expect(AUTO_KEY).toBe('quire:auto-update-check');
    expect(LAST_KEY).toBe('quire:last-update-check');
    const s = store({ 'quire:auto-update-check': 'true', 'quire:last-update-check': String(1_000) });
    expect(readAutoCheck(s)).toBe(true);
    expect(lastChecked(s)).toBe(1_000);
  });

  test('runs at most once a day, and again when the clock went back', () => {
    const now = 10 * DAY_MS;
    expect(dueForAutoCheck(null, now)).toBe(true);
    expect(dueForAutoCheck(now - DAY_MS + 1, now)).toBe(false);
    expect(dueForAutoCheck(now - DAY_MS, now)).toBe(true);
    expect(dueForAutoCheck(now + 5, now)).toBe(true);
    const s = store({ [AUTO_KEY]: 'true' });
    expect(shouldCheckAtStart(s, now)).toBe(true);
    markChecked(now, s);
    expect(shouldCheckAtStart(s, now + 60_000)).toBe(false);
    expect(shouldCheckAtStart(s, now + DAY_MS)).toBe(true);
  });

  test('an unreadable time counts as never checked', () => {
    expect(lastChecked(store({ [LAST_KEY]: 'soon' }))).toBe(null);
    expect(lastChecked(null)).toBe(null);
  });

  test('says what a check found', () => {
    expect(checkWords('0.15.0')).toBe('Chatterleaf 0.15.0 is out.');
    expect(checkWords(null)).toBe('You have the latest version.');
  });
});

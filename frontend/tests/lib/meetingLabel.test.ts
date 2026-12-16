import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { meetingLabel, shortDate } from '../../src/lib/meetingLabel';

const fixture = JSON.parse(readFileSync(path.join(__dirname, '../../../docs/vault-fixtures/naming.json'), 'utf8'));
const day = new Date(2026, 10, 3, 16, 5).toISOString();
const name = (title: string, at: string | null = day) => meetingLabel(title, at).title;
const spaces = (s: string) => s.replace(/\s/g, ' ');

describe('a meeting in a list', () => {
  test('default names become short ones, by the shared cases', () => {
    for (const t of fixture.defaultTitles.yes.filter(Boolean)) expect(name(t)).toMatch(/^(New meeting|New recording|Thoughts)$/);
    for (const t of fixture.defaultTitles.no) expect(meetingLabel(t, day).unnamed).toBe(false);
  });
  test('a default name gives the start, not when the recording was saved', () => {
    // Saved two hours later, or recovered days later
    for (const saved of [day, new Date(2026, 10, 9, 9, 0).toISOString(), null]) {
      expect(meetingLabel('Meeting 03_11_26_14_05_09', saved).when).toEqual(new Date(2026, 10, 3, 14, 5, 9));
      expect(meetingLabel('Recording, 3 Nov 2026 14:05', saved).when).toEqual(new Date(2026, 10, 3, 14, 5));
    }
  });
  test('its own day in front is left out, with any separator', () => {
    expect(name('2026-11-03 Budget review')).toBe('Budget review');
    expect(name('2026-11-03 - Budget review')).toBe('Budget review');
    expect(name('Budget review')).toBe('Budget review');
  });
  test('another day, a span of days, or no date to show keeps the name whole', () => {
    for (const t of ['2026-12-01 Budget review', '2026-11-03 to 2026-11-05 offsite', '2026-11-03 - 2026-11-05 offsite', '2026-11-03', '2026-11-03 -']) expect(name(t)).toBe(t);
    expect(name('2026-11-03 Budget review', null)).toBe('2026-11-03 Budget review');
  });
  test('time today, month and day this year, short numbers before', () => {
    const now = new Date(2026, 11, 16, 18, 0);
    const show = (when: Date | null, unnamed = false) => spaces(shortDate({ when, unnamed }, now, 'en-US'));
    expect(show(new Date(2026, 11, 16, 14, 5))).toBe('2:05 PM');
    expect(show(new Date(2026, 11, 9, 14, 5))).toBe('Dec 9');
    expect(show(new Date(2025, 11, 16, 14, 5))).toBe('12.16.25');
    expect(show(new Date(2026, 11, 9, 14, 5), true)).toBe('Dec 9, 2:05 PM');
    expect(show(null)).toBe('');
  });
});

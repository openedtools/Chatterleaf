import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { listTitle, shortDate } from '../../src/lib/meetingLabel';

const fixture = JSON.parse(readFileSync(path.join(__dirname, '../../../docs/vault-fixtures/naming.json'), 'utf8'));
const at = (y: number, mo: number, d: number, h = 14, mi = 5) => new Date(y, mo - 1, d, h, mi).toISOString();
const day = at(2026, 11, 3);

describe('a meeting in a list', () => {
  test('default names become short ones, by the shared cases', () => {
    for (const t of fixture.defaultTitles.yes.filter(Boolean)) expect(listTitle(t, day)).toMatch(/^(New meeting|New recording|Thoughts)$/);
  });
  test('its own day in front is left out, another day is kept', () => {
    expect(listTitle('2026-11-03 Budget review', day)).toBe('Budget review');
    expect(listTitle('2026-12-01 Budget review', day)).toBe('2026-12-01 Budget review');
    expect(listTitle('Budget review', day)).toBe('Budget review');
    expect(listTitle('2026-11-03', day)).toBe('2026-11-03');
  });
  test('with no date to show beside it, the name stays whole', () => {
    expect(listTitle('2026-11-03 Budget review', null)).toBe('2026-11-03 Budget review');
    expect(listTitle('Meeting 03_11_26_14_05_09', 'x')).toBe('Meeting 03_11_26_14_05_09');
  });
  test('time today, month and day this year, short numbers before', () => {
    const now = new Date(2026, 11, 16, 18, 0);
    expect(shortDate(at(2026, 12, 16), now, 'en-US').replace(/\s/g, ' ')).toBe('2:05 PM');
    expect(shortDate(at(2026, 12, 9), now, 'en-US')).toBe('Dec 9');
    expect(shortDate(at(2025, 12, 16), now, 'en-US')).toBe('12.16.25');
    expect(shortDate(undefined, now)).toBe('');
  });
});

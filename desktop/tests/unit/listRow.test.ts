import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { defaultName, listDate, listRow } from '../../src/lib/listRow';

const now = new Date('2026-12-16T18:00:00Z');
const zone = { locale: 'en-US', timeZone: 'UTC' };
const row = (title: string, created_at: string | null) => listRow({ title, created_at }, now, zone);
// Times may use a narrow space before AM and PM
const plain = (s: string) => s.replace(/\u202f/g, ' ');

test('the date is the time today, the day this year and numbers before', () => {
  expect(plain(listDate(new Date('2026-12-16T14:05:00Z'), now, zone))).toBe('2:05 PM');
  expect(listDate(new Date('2026-12-15T23:59:00Z'), now, zone)).toBe('Dec 15');
  expect(listDate(new Date('2025-12-16T14:05:00Z'), now, zone)).toBe('12.16.25');
  expect(listDate(null, now, zone)).toBe('');
  // Today is today on this computer's clock
  expect(plain(listDate(new Date('2026-12-17T03:00:00Z'), new Date('2026-12-17T04:00:00Z'), { ...zone, timeZone: 'America/New_York' }))).toBe('10:00 PM');
});

describe('default names', () => {
  const shared = JSON.parse(readFileSync(path.join(import.meta.dir, '../../../docs/vault-fixtures/naming.json'), 'utf8')).defaultTitles;
  test('follow the cases both apps share', () => {
    for (const title of shared.yes) expect(defaultName(title), title).not.toBeNull();
    for (const title of shared.no) expect(defaultName(title), title).toBeNull();
  });

  test('read as what they are, with the time they began', () => {
    expect(row('Recording, 3 Nov 2026 14:05', null).name).toBe('New recording');
    expect(row('Thoughts, 3 Nov 2026 14:05', null).name).toBe('Thoughts');
    expect(row('', '2026-12-16T14:05:00Z').name).toBe('New meeting');
    const { name, when } = row('', '2026-12-09T14:05:00Z');
    expect([name, plain(when)]).toEqual(['New meeting', 'Dec 9, 2:05 PM']);
    expect(plain(row('', '2026-12-16T14:05:00Z').when)).toBe('2:05 PM');
    // The name's own time wins over when it was saved
    expect(defaultName('Meeting 03_11_26_14_05_09')?.at).toEqual(new Date(2026, 10, 3, 14, 5));
    expect(defaultName('Meeting 2026-11-03_14-05-09')?.at).toEqual(new Date(2026, 10, 3, 14, 5));
  });
});

test("the meeting's own day in front of its name is left out, other days stay", () => {
  const at = '2026-11-03T14:05:00Z';
  expect(row('2026-11-03 Budget review', at).name).toBe('Budget review');
  expect(row('2026-11-03 - Budget review', at).name).toBe('Budget review');
  expect(row('2026-11-04 Budget review', at).name).toBe('2026-11-04 Budget review');
  expect(row('2026-11-03 to 2026-11-05', at).name).toBe('2026-11-03 to 2026-11-05');
  expect(row('2026-11-03', at).name).toBe('2026-11-03');
  expect(row('2026-11-03 Budget review', null).name).toBe('2026-11-03 Budget review');
});

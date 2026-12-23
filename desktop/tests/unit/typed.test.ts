import { describe, expect, test } from 'bun:test';
import { groups, isDone, lateFirst, markDone, type Promised } from '../../src/lib/promises';
import { dueDay, isOverdue, markLine, whoWasThere } from '../../src/lib/typed';

const day = (d: Date | null) => d && [d.getFullYear(), d.getMonth() + 1, d.getDate()].join('-');
// A Thursday, in the middle of the day wherever the tests run
const MET = new Date(2026, 11, 3, 12).toISOString();
const vow = (task: string, more: Partial<Promised> = {}): Promised => ({ task, by: [{ id: null, name: 'You' }], due: null, at: null, meeting: { id: 'm1', title: 'Pond', created_at: MET }, ...more });

describe('typed meetings', () => {
  test('a line becomes a promise or a decision and keeps its words', () => {
    expect(markLine('', 0, 'me')).toEqual({ text: '- [ ] me: ', at: 10 });
    expect(markLine('one\nchase the hall\nthree', 6, 'Lou')).toEqual({ text: 'one\n- [ ] Lou: chase the hall\nthree', at: 29 });
    expect(markLine('- two benches', 13, null).text).toBe('- Decision: two benches');
    expect(markLine('- [x] two benches', 3, null).text).toBe('- Decision: two benches');
    expect(markLine('Decision: call Lou', 0, '').text).toBe('- [ ] call Lou');
    // The start of a line after another
    expect(markLine('one\n', 4, 'me').text).toBe('one\n- [ ] me: ');
  });

  test('a due day is reckoned from the meeting, and only when it is certain', () => {
    expect(day(dueDay('Friday', MET))).toBe('2026-12-4');
    expect(day(dueDay('Thu', MET))).toBe('2026-12-10');
    expect(day(dueDay('tomorrow.', MET))).toBe('2026-12-4');
    expect(day(dueDay('14 January', MET))).toBe('2027-1-14');
    expect(day(dueDay('Dec 18th', MET))).toBe('2026-12-18');
    expect(day(dueDay('Monday, 7 December 2026', MET))).toBe('2026-12-7');
    expect(day(dueDay('2026-12-09', MET))).toBe('2026-12-9');
    for (const words of ['next Friday', 'end of March', '5/12', 'soon', '31 June', 'marching 5 bands', '']) expect(dueDay(words, MET)).toBeNull();
    expect(dueDay('Friday', null)).toBeNull();
  });

  test('late begins the day after, and comes first', () => {
    expect(isOverdue('Friday', MET, new Date(2026, 11, 4, 23))).toBe(false);
    expect(isOverdue('Friday', MET, new Date(2026, 11, 5, 0, 1))).toBe(true);
    const all = [vow('a'), vow('b', { due: '10 December' }), vow('c', { due: 'Friday' }), vow('d', { due: '20 December' })];
    expect(lateFirst(all, new Date(2026, 11, 12)).map((p) => p.task)).toEqual(['c', 'b', 'a', 'd']);
  });

  test('a tick in the note counts, and can be taken back here', () => {
    const p = vow('a', { line: '[x] me: a', done: true });
    expect(isDone(p, {})).toBe(true);
    const kept = new Map<string, string>();
    const store = { getItem: (k: string) => kept.get(k) ?? null, setItem: (k: string, v: string) => void kept.set(k, v), removeItem: () => {} };
    expect(isDone(p, markDone(p, false, new Date(), store).done)).toBe(false);
  });

  test('with nobody marked as you, your own still come first; no owner has a name of its own', () => {
    const all = { me: null, promises: [vow('x', { by: [] }), vow('y', { by: [{ id: 'l', name: 'Lou' }] }), vow('z')] };
    const found = groups(all, {}, { who: 'all', days: 0, done: false });
    expect(found.map((g) => [g.name, g.mine])).toEqual([['You', true], ['Lou', false], ['No one named', false]]);
  });

  test('someone heard twice is there once', () => {
    const s = (key: string, person_id: string | null, name: string | null, lines: number) => ({ key, person_id, name, lines, voice: false });
    expect(whoWasThere([s('S1', 'a', 'Ada', 0), s('S2', null, null, 4), s('S3', 'a', 'Ada', 9)])).toEqual([{ key: 'S3', name: 'Ada', spoke: true }]);
  });
});

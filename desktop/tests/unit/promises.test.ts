import { describe, expect, test } from 'bun:test';
import { DONE_KEY, groups, markDone, names, promiseKey, readDone, type Promised, type Promises } from '../../src/lib/promises';

const store = () => {
  const m = new Map<string, string>();
  return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v), removeItem: (k: string) => void m.delete(k) };
};
const vow = (task: string, who: string[], day: string | null = '2026-11-12', meeting = 'm1'): Promised => ({
  task, by: who.map((w) => ({ id: w.startsWith('?') ? null : `person-${w}`, name: w })), due: null, at: null, meeting: { id: meeting, title: 'Pond', created_at: day && `${day}T10:00:00.000Z` },
});
const now = new Date('2026-12-01T10:00:00.000Z');
const all: Promises = { me: { id: 'person-sam', name: 'sam' }, promises: [vow('a', ['lou']), vow('b', ['lou']), vow('c', ['sam']), vow('d', ['sam', 'lou']), vow('e', ['?The treasurer'], null), vow('f', ['priya'], '2026-01-05')] };
const open = { who: 'all', days: 90, done: false } as const;

describe('promises', () => {
  test('yours come first, then whoever has most; old ones wait, an unknown day does not', () => {
    expect(groups(all, {}, open, now).map((g) => [g.name, g.promises.length, g.mine])).toEqual([['sam', 1, true], ['lou', 2, false], ['?The treasurer', 1, false], ['sam and lou', 1, false]]);
    expect(groups(all, {}, { ...open, days: 0 }, now).some((g) => g.name === 'priya')).toBe(true);
  });

  test('yours and other people’s part the list in two', () => {
    const tasks = (who: 'me' | 'others') => groups(all, {}, { ...open, who, days: 0 }, now).flatMap((g) => g.promises.map((p) => p.task)).sort();
    expect(tasks('me')).toEqual(['c', 'd']);
    expect(tasks('others')).toEqual(['a', 'b', 'e', 'f']);
  });

  test('a tick is kept, hides it, and can be taken back', () => {
    const s = store();
    const { done, kept } = markDone(all.promises[0], true, now, s);
    expect(kept).toBe(true);
    expect(readDone(s)).toEqual(done);
    expect(groups(all, done, open, now).find((g) => g.name === 'lou')?.promises.map((p) => p.task)).toEqual(['b']);
    expect(groups(all, done, { ...open, done: true }, now).find((g) => g.name === 'lou')?.promises.length).toBe(2);
    expect(markDone(all.promises[0], false, now, s).done).toEqual({});
  });

  test('the same words in another meeting, or for someone else, are another promise', () => {
    const keys = [vow('A ', ['lou']), vow('a', ['lou']), vow('a', ['sam']), vow('a', ['lou'], null, 'm2')].map(promiseKey);
    expect(keys[0]).toBe(keys[1]);
    expect(new Set(keys).size).toBe(3);
  });

  test('damaged ticks are no ticks, and a full disk says so', () => {
    const s = store();
    s.setItem(DONE_KEY, '[1');
    expect(readDone(s)).toEqual({});
    expect(markDone(all.promises[0], true, now, { ...s, setItem: () => { throw new Error('full'); } }).kept).toBe(false);
  });

  test('names read as words', () => {
    expect(names([])).toBe('');
    expect(names(['a', 'b', 'c'].map((name) => ({ id: null, name })))).toBe('a, b and c');
  });
});

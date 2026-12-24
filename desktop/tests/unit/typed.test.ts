import { describe, expect, test } from 'bun:test';
import { groups, homePromises, isDone, lateFirst, markDone, promiseKey, type Promised } from '../../src/lib/promises';
import { boxAt, boxesIn, boxKey, dueDay, firstWords, isOverdue, markLine, namesIn, pastBox, soundsPromised, tickBox, whoWasThere } from '../../src/lib/typed';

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
    // Given to someone else: the old name goes, the tick stays; a picture is left alone
    expect(markLine('- [x] Lou: chase', 0, 'Dana', ['Lou', 'Dana']).text).toBe('- [x] Dana: chase');
    expect(markLine('- [ ] call Lou: urgent', 0, 'me', ['Lou']).text).toBe('- [ ] me: call Lou: urgent');
    expect(markLine('[image 3f2a9c1b]', 3, 'me')).toEqual({ text: '[image 3f2a9c1b]', at: 3 });
    // The start of a line after another
    expect(markLine('one\n', 4, 'me').text).toBe('one\n- [ ] me: ');
  });

  test('marked the same way again, a line is plain', () => {
    expect(markLine('- [ ] Lou: chase', 0, 'Lou', ['Lou']).text).toBe('chase');
    expect(markLine('- Decision: two benches', 0, null).text).toBe('two benches');
    expect(markLine('- [ ] **Lou**: chase', 0, 'Dana', ['Lou']).text).toBe('- [ ] Dana: chase');
    // From a promise to a decision, the name goes too
    expect(markLine('- [ ] Lou: two benches', 0, null, ['Lou']).text).toBe('- Decision: two benches');
  });

  test('several names typed at once are several people', () => {
    expect(namesIn('priya, tom and Lou Gray')).toEqual(['priya', 'tom', 'Lou Gray']);
    expect(namesIn('Ada; and Sam & ')).toEqual(['Ada', 'Sam &']);
    expect(namesIn('Finch, Ada', ['Finch, Ada'])).toEqual(['Finch, Ada']);
    expect(namesIn('Andy Sanders')).toEqual(['Andy Sanders']);
  });

  test('a plain sentence that reads like a promise is offered', () => {
    const none = new Set<string>();
    const of = (text: string, people: string[] = ['Tom Hale', 'Priya']) => {
      const s = soundsPromised(text, people, null, none);
      return s && [s.who, s.words];
    };
    expect(of('Tom to ring the Hales by thurs')).toEqual(['Tom Hale', 'ring the Hales by thurs']);
    expect(of("one\n- i'll send the budget\nrain")).toEqual(['me', 'send the budget']);
    expect(of('Priya will book it')).toEqual(['Priya', 'book it']);
    for (const no of ['Sam to ring them', 'Tom will not come', 'I will be late', '- [ ] Tom: ring', 'talked to Tom', 'Tom to']) expect(of(no)).toBeNull();
    // Two Toms: nobody is guessed
    expect(of('Tom to ring', ['Tom Hale', 'Tom Reed'])).toBeNull();
    // Not while it is typed, nor once refused
    expect(soundsPromised('Priya will book it', ['Priya'], 5, none)).toBeNull();
    expect(soundsPromised('Priya will book it', ['Priya'], null, new Set(['Priya will book it']))).toBeNull();
  });

  test('how notes begin', () => {
    expect(firstWords('\n[image 3f2a9c1b]\n- [ ] me: send budget\\_2026')).toBe('me: send budget_2026');
    expect(firstWords('## Sports day')).toBe('Sports day');
    expect(firstWords(' \n---')).toBeNull();
    expect(firstWords('a'.repeat(70))).toBe(`${'a'.repeat(60)}\u2026`);
  });

  test('a due day is reckoned from the meeting, and only when it is certain', () => {
    expect(day(dueDay('Friday', MET))).toBe('2026-12-4');
    expect(day(dueDay('Thu', MET))).toBe('2026-12-10');
    expect(day(dueDay('tomorrow.', MET))).toBe('2026-12-4');
    expect(day(dueDay('14 January', MET))).toBe('2027-1-14');
    expect(day(dueDay('Dec 18th', MET))).toBe('2026-12-18');
    expect(day(dueDay('Monday, 7 December 2026', MET))).toBe('2026-12-7');
    expect(day(dueDay('2026-12-09', MET))).toBe('2026-12-9');
    for (const words of ['next Friday', 'end of March', '5/12', 'soon', '31 June', '3 markets', '10%', 'Mary', '']) expect(dueDay(words, MET)).toBeNull();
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
    // A summary's tick for the same words is another matter
    expect(promiseKey(p)).not.toBe(promiseKey({ ...p, line: null }));
    const kept = new Map<string, string>();
    const store = { getItem: (k: string) => kept.get(k) ?? null, setItem: (k: string, v: string) => void kept.set(k, v), removeItem: () => {} };
    expect(isDone(p, markDone(p, false, new Date(), store).done)).toBe(false);
  });

  test('with nobody marked as you, your own still come first; no owner has a name of its own', () => {
    const all = { me: null, promises: [vow('x', { by: [] }), vow('y', { by: [{ id: 'l', name: 'Lou' }] }), vow('z')] };
    const found = groups(all, {}, { who: 'all', days: 0, done: false });
    expect(found.map((g) => [g.name, g.mine])).toEqual([['You', true], ['Lou', false], ['No one named', false]]);
  });

  test('boxes are found as the core reads them, and ticked in the text', () => {
    const text = 'Frost\n- [ ] me: send it\n  * [x] Lou: chase\n[] ring\n- [image 1]\n1. [ ] no\n- [ ]';
    const boxes = boxesIn(text);
    expect(boxes.map((b) => [text.slice(b.words, b.end), b.done])).toEqual([['me: send it', false], ['Lou: chase', true], ['ring', false]]);
    expect(tickBox(text, boxes[0])).toBe(text.replace('- [ ] me', '- [x] me'));
    expect(tickBox(text, boxes[1])).toBe(text.replace('[x]', '[ ]'));
    expect(tickBox(text, boxes[2])).toBe(text.replace('[] ', '[x] '));
    expect(boxAt('', 0)).toBeNull();
  });

  test('a box is one piece to the cursor and the keys', () => {
    const text = 'one\n- [ ] two\n- [ ] ';
    // Into the mark: on to the words; back from the words: the line above
    expect([pastBox(text, 4, 3), pastBox(text, 7, null), pastBox(text, 9, 10), pastBox(text, 11, 10), pastBox(text, 2, 1)]).toEqual([10, 10, 3, null, null]);
    expect(pastBox('- [ ] a', 5, 6)).toBe(6);
    expect(boxKey(text, 10, 'Backspace')).toEqual({ text: 'one\ntwo\n- [ ] ', at: 4 });
    expect(boxKey(text, 10, 'Enter')).toEqual({ text: 'one\n\n- [ ] two\n- [ ] ', at: 11 });
    expect(boxKey(text, 20, 'Enter')).toEqual({ text: 'one\n- [ ] two\n', at: 14 });
    expect(boxKey(text, 3, 'Delete')).toEqual({ text: 'onetwo\n- [ ] ', at: 3 });
    expect([boxKey(text, 12, 'Backspace'), boxKey(text, 13, 'Enter'), boxKey(text, 1, 'Delete'), boxKey(text, 10, 'a')]).toEqual([null, null, null, null]);
  });

  test('Home shows three of yours, the late first, then the newest', () => {
    const met = (created_at: string) => ({ id: created_at, title: 'x', created_at });
    const all = { me: null, promises: [vow('old', { meeting: met('2026-11-01T10:00:00Z') }), vow('new', { meeting: met('2026-12-01T10:00:00Z') }), vow('late', { due: 'Friday' }), vow('mid', { meeting: met('2026-11-20T10:00:00Z') }), vow('theirs', { by: [{ id: 'l', name: 'Lou' }] }), vow('done', { line: 'done', done: true })] };
    const now = new Date(2026, 11, 12);
    const { shown, open } = homePromises(all, {}, new Set(), 3, now);
    expect(shown.map((p) => p.task)).toEqual(['late', 'new', 'mid']);
    expect(open).toBe(4);
    // Just ticked: still in sight, no longer counted
    const late = all.promises[2];
    const after = homePromises(all, { [promiseKey(late)]: 'x' }, new Set([promiseKey(late)]), 3, now);
    expect([after.shown[0].task, after.open]).toEqual(['late', 3]);
    expect(homePromises(null, {}, new Set())).toEqual({ shown: [], open: 0 });
  });

  test('someone heard twice is there once', () => {
    const s = (key: string, person_id: string | null, name: string | null, lines: number) => ({ key, person_id, name, lines, voice: false });
    expect(whoWasThere([s('S1', 'a', 'Ada', 0), s('S2', null, null, 4), s('S3', 'a', 'Ada', 9)])).toEqual([{ key: 'S3', name: 'Ada', spoke: true }]);
  });

  test('a box pasted with more room round it is a box here as in the core', () => {
    expect(boxesIn('-  [ ] me: call\n[x]\tLou: ring\n- [ ]').map((b) => b.done)).toEqual([false, true]);
    expect(tickBox('-  [ ] me: call', boxAt('-  [ ] me: call', 9)!)).toBe('-  [x] me: call');
  });
});

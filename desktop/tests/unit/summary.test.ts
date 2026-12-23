import { expect, test } from 'bun:test';
import { apply, type WriterState } from '../../src/lib/summary';

const start: WriterState = { phase: 'starting', text: 'The earlier summary.', live: '', step: null, problem: null, times: [] };
const id = 'meeting-pond-committee';

test('reading parts, then writing, streams the text and keeps the earlier summary until done', () => {
  let s = apply(start, { meeting_id: id, state: 'reading', part: 1, parts: 3 });
  expect(s.step).toBe('Reading part 1 of 3');
  s = apply(s, { meeting_id: id, state: 'writing' });
  s = apply(s, { meeting_id: id, state: 'text', text: '## Summary\n' });
  s = apply(s, { meeting_id: id, state: 'text', text: 'Two benches.' });
  expect(s).toMatchObject({ phase: 'writing', live: '## Summary\nTwo benches.', step: null, text: 'The earlier summary.' });
  s = apply(s, { meeting_id: id, state: 'done', text: '## Summary\nTwo benches.', decision_times: [{ text: 'Two benches', at: 430 }] });
  expect(s).toMatchObject({ phase: 'idle', text: '## Summary\nTwo benches.', live: '', times: [{ text: 'Two benches', at: 430 }] });
});

test('stopping or failing keeps the earlier summary; failing says why', () => {
  const writing = apply(apply(start, { meeting_id: id, state: 'writing' }), { meeting_id: id, state: 'text', text: 'Half' });
  expect(apply(writing, { meeting_id: id, state: 'cancelled' })).toMatchObject({ phase: 'idle', text: 'The earlier summary.', live: '' });
  expect(apply(writing, { meeting_id: id, state: 'failed', message: 'Groq is busy. Try again.' })).toMatchObject({
    phase: 'failed',
    text: 'The earlier summary.',
    problem: 'Groq is busy. Try again.',
  });
  expect(apply(writing, { meeting_id: id, state: 'failed' }).problem).toBe('The summary could not be written.');
});

test('a rename changes nothing in the summary itself', () => {
  expect(apply(start, { meeting_id: id, state: 'renamed', title: 'Benches and taps' })).toEqual(start);
});

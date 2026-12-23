import { expect, test } from 'bun:test';
import { apply, clock, readyNote, UNSURE, unsure, type Snapshot } from '../../src/lib/recording';
import { VoiceGate } from '../../src/lib/voiceGate';

const start: Snapshot = {
  phase: 'recording',
  meeting_id: 'meeting-made-up',
  title: 'Meeting, 20 Dec 2026 09:05',
  folder: '/made/up',
  seconds: 0,
  lines: [],
  model: 'loading',
  model_message: null,
  microphone: 'Desk microphone',
  system_audio: null,
  bookmarks: [],
  waiting_seconds: 0,
  problems: [],
};

test('lines arrive once each, the time only moves forward while recording', () => {
  const line = { id: 't1', text: 'The pond needs a pump.', start: 0, end: 2, side: null };
  let s = apply(start, { kind: 'line', line })!;
  s = apply(s, { kind: 'line', line })!;
  expect(s.lines).toHaveLength(1);
  s = apply(s, { kind: 'level', peak: 0.2, seconds: 5 })!;
  expect(s.seconds).toBe(5);
  s = apply(s, { kind: 'level', peak: 0.2, seconds: 4 })!;
  expect(s.seconds).toBe(5);
  s = apply(s, { kind: 'state', phase: 'paused', seconds: 5, meeting_id: start.meeting_id })!;
  s = apply(s, { kind: 'level', peak: 0.2, seconds: 9 })!;
  expect(s).toMatchObject({ phase: 'paused', seconds: 5 });
});

test('the getting-ready note shows while the model loads and goes when it is ready', () => {
  expect(readyNote(start)).toContain('Getting the speech model ready');
  const ready = apply(start, { kind: 'model', state: 'ready', message: null })!;
  expect(readyNote(ready)).toBeNull();
  const failed = apply(start, { kind: 'model', state: 'failed', message: 'Not loaded; audio still saved.' })!;
  expect(readyNote(failed)).toBe('Not loaded; audio still saved.');
});

test('problems are listed once; saving with a problem keeps it', () => {
  let s = apply(start, { kind: 'problem', message: 'Disk full.' })!;
  s = apply(s, { kind: 'problem', message: 'Disk full.' })!;
  s = apply(s, { kind: 'saved', meeting_id: start.meeting_id, audio_file: null, problem: 'Pieces kept.' })!;
  expect(s.problems).toEqual(['Disk full.', 'Pieces kept.']);
  expect(s.phase).toBe('saved');
  expect(apply(null, { kind: 'line', line: { id: 'x', text: 'x', start: 0, end: 1, side: null } })).toBeNull();
});

test('the clock reads minutes and seconds, and hours once there are some', () => {
  expect(clock(0)).toBe('00:00');
  expect(clock(247.9)).toBe('04:07');
  expect(clock(3727)).toBe('1:02:07');
});

test('the voice gate stays flat for a steady room hum and wakes for speech over it', () => {
  const gate = new VoiceGate();
  // A steady hum, peaks around 0.02
  for (let i = 0; i < 60; i++) expect(gate.hear(0.02 + (i % 3) * 0.002)).toBe(0);
  // Someone speaks
  let loudest = 0;
  for (let i = 0; i < 6; i++) loudest = Math.max(loudest, gate.hear(0.25));
  expect(loudest).toBeGreaterThan(0.5);
  // And falls quiet again within about half a second
  for (let i = 0; i < 8; i++) gate.hear(0.02);
  expect(gate.voice).toBe(0);
});

test('silence and broken readings never move the line', () => {
  const gate = new VoiceGate();
  for (const p of [0, 0, Number.NaN, -1, 0]) expect(gate.hear(p)).toBe(0);
});

test('a preview of words still spoken is replaced by their line, and a late one is left out', () => {
  let s = apply(start, { kind: 'preview', start: 4, text: 'The pond needs' })!;
  expect(s.preview).toEqual({ start: 4, text: 'The pond needs' });
  s = apply(s, { kind: 'preview', start: 4, text: 'The pond needs a pump' })!;
  expect(s.preview?.text).toBe('The pond needs a pump');
  s = apply(s, { kind: 'line', line: { id: 't1', text: 'The pond needs a pump.', start: 4, end: 6, side: null } })!;
  expect(s.preview).toBeNull();
  // Made before the line came, heard after it
  s = apply(s, { kind: 'preview', start: 4, text: 'The pond needs a pump' })!;
  expect(s.preview).toBeNull();
  // The next words keep their preview when the line before them comes
  s = apply(s, { kind: 'preview', start: 7, text: 'And the gate' })!;
  s = apply(s, { kind: 'line', line: { id: 't0', text: 'Late.', start: 6, end: 6.5, side: null } })!;
  expect(s.preview?.text).toBe('And the gate');
  s = apply(s, { kind: 'state', phase: 'paused', seconds: 8, meeting_id: start.meeting_id })!;
  expect(s.preview).toBeNull();
});

test('a dot only for a line the model was unsure of, and none when the engine does not say', () => {
  expect(unsure(0.97)).toBeNull();
  expect(unsure(UNSURE)).toBeNull();
  expect(unsure(0.6)?.level).toBe('some');
  expect(unsure(0.2)?.level).toBe('very');
  expect(unsure(0)?.level).toBe('very');
  for (const none of [null, undefined, Number.NaN]) expect(unsure(none)).toBeNull();
});

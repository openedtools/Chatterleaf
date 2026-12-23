import { describe, expect, test } from 'bun:test';
import {
  audioWords,
  clamp,
  continuedLabel,
  defaultMeetingTitle,
  forgetFresh,
  forKey,
  freshTitle,
  holdsWords,
  keep,
  markFresh,
  readingParagraphs,
  readKept,
  SIDEBAR,
  SPLIT,
} from '../../src/lib/meetings';
import type { AudioView, Segment } from '../../src/lib/types';

const store = () => {
  const m = new Map<string, string>();
  return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v) };
};

const line = (id: string, start: number, end: number, who: string | null, text = 'The heron came back to the pond.'): Segment => ({
  id,
  text,
  start,
  end,
  speaker_key: who,
  speaker_name: null,
});

describe('default meeting names', () => {
  test('read as the earlier app writes them, in local time', () => {
    expect(defaultMeetingTitle(new Date(2026, 10, 2, 14, 5))).toBe('Meeting, 2 Nov 2026 14:05');
    expect(defaultMeetingTitle(new Date(2027, 0, 9, 8, 0))).toBe('Meeting, 9 Jan 2027 08:00');
  });
});

describe('meetings made here', () => {
  test('are remembered with their name until forgotten', () => {
    const s = store();
    expect(freshTitle('meeting-a', s)).toBeNull();
    markFresh('meeting-a', 'Meeting, 2 Nov 2026 14:05', s);
    markFresh('meeting-b', 'Meeting, 3 Nov 2026 09:00', s);
    expect(freshTitle('meeting-a', s)).toBe('Meeting, 2 Nov 2026 14:05');
    forgetFresh('meeting-a', s);
    expect(freshTitle('meeting-a', s)).toBeNull();
    expect(freshTitle('meeting-b', s)).toBe('Meeting, 3 Nov 2026 09:00');
  });

  test('a broken list is read as empty', () => {
    const s = store();
    s.setItem('chatterleaf.freshMeetings', '[1,2');
    expect(freshTitle('meeting-a', s)).toBeNull();
  });
});

describe('widths and shares', () => {
  test('stay within bounds and are kept', () => {
    const s = store();
    expect(readKept(SIDEBAR, s)).toBe(236);
    keep(SIDEBAR, 900, s);
    expect(readKept(SIDEBAR, s)).toBe(480);
    keep(SIDEBAR, 10, s);
    expect(readKept(SIDEBAR, s)).toBe(192);
    s.setItem(SPLIT.key, 'not a number');
    expect(readKept(SPLIT, s)).toBe(SPLIT.start);
    expect(clamp(SPLIT, 95)).toBe(80);
    expect(clamp(SPLIT, 5)).toBe(20);
  });

  test('keys move them by a step, Home and End go to the ends', () => {
    expect(forKey(SIDEBAR, 236, 'ArrowRight')).toBe(252);
    expect(forKey(SIDEBAR, 236, 'ArrowLeft')).toBe(220);
    expect(forKey(SIDEBAR, 476, 'ArrowRight')).toBe(480);
    expect(forKey(SPLIT, 48, 'Home')).toBe(20);
    expect(forKey(SPLIT, 48, 'End')).toBe(80);
    expect(forKey(SPLIT, 48, 'a')).toBeNull();
  });
});

describe('paragraphs', () => {
  test('one speaker with short pauses is one paragraph under the first time', () => {
    const p = readingParagraphs([line('1', 0, 3, 'S1'), line('2', 4, 7, 'S1'), line('3', 8, 10, 'S2'), line('4', 15, 17, 'S2')]);
    expect(p.map((x) => x.lines.map((l) => l.id))).toEqual([['1', '2'], ['3'], ['4']]);
    expect(p[0].start).toBe(0);
    expect(p[0].speaker).toBe('Speaker 1');
  });

  test('a paragraph never runs past a minute or 700 characters', () => {
    const long = Array.from({ length: 30 }, (_, i) => line(`l${i}`, i * 3, i * 3 + 2.5, 'S1'));
    const p = readingParagraphs(long);
    for (const x of p) expect((x.lines.at(-1)!.end ?? 0) - (x.start ?? 0)).toBeLessThanOrEqual(60);
    const wordy = Array.from({ length: 6 }, (_, i) => line(`w${i}`, i * 2, i * 2 + 1.5, 'S1', 'x'.repeat(200)));
    expect(readingParagraphs(wordy).map((x) => x.lines.length)).toEqual([3, 3]);
  });

  test('a continued part always starts a paragraph, with its divider', () => {
    const p = readingParagraphs([line('1', 0, 3, 'S1'), line('2', 4, 7, 'S1'), line('3', 7.5, 9, 'S1')], [{ part: 2, offset_s: 7.5, started_at: '2026-11-12T15:00:00Z' }]);
    expect(p.map((x) => x.lines.length)).toEqual([2, 1]);
    expect(p[1].part?.part).toBe(2);
    expect(p[0].part).toBeNull();
  });
});

describe('continued divider', () => {
  test('says the time on the same day, the date on another, the year when it differs', () => {
    expect(continuedLabel('2026-11-12T15:05:00Z', '2026-11-12T10:00:00Z', 'UTC')).toBe('Continued at 15:05');
    expect(continuedLabel('2026-12-01T14:05:00Z', '2026-11-12T10:00:00Z', 'UTC')).toBe('Continued 1 Dec, 14:05');
    expect(continuedLabel('2027-01-03T09:30:00Z', '2026-11-12T10:00:00Z', 'UTC')).toBe('Continued 3 Jan 2027, 09:30');
    expect(continuedLabel(null, '2026-11-12T10:00:00Z')).toBe('Continued');
    expect(continuedLabel('not a date', null)).toBe('Continued');
  });
});

describe('audio in words', () => {
  const base: AudioView = { state: 'present', mode: 'audio', retention: 'd7', expires_at: null, deleted_at: null, finalized: true, has_folder: true, elsewhere: false };
  const now = new Date('2026-12-20T12:00:00Z');
  test('each state', () => {
    expect(audioWords(base, now, 'UTC')).toBe('Audio kept');
    expect(audioWords({ ...base, expires_at: '2027-01-08T12:00:00Z' }, now, 'UTC')).toBe('Audio kept until 8 Jan');
    expect(audioWords({ ...base, expires_at: '2026-12-19T12:00:00Z' }, now, 'UTC')).toBe('Audio deletion pending');
    expect(audioWords({ ...base, retention: 'keep', expires_at: '2026-12-19T12:00:00Z' }, now, 'UTC')).toBe('Audio kept');
    expect(audioWords({ ...base, state: 'deleted', deleted_at: '2026-11-08T09:00:00Z' }, now, 'UTC')).toBe('Audio deleted on 8 Nov');
    expect(audioWords({ ...base, mode: 'transcript_only', state: 'none' }, now, 'UTC')).toBe('No audio saved');
    expect(audioWords({ ...base, state: 'none' }, now, 'UTC')).toBe('No audio saved');
  });
  test('nothing for a meeting with no recording yet', () => {
    expect(audioWords({ ...base, state: 'none', has_folder: false }, now)).toBeNull();
    expect(audioWords(null, now)).toBeNull();
  });
});

test('words that stand on their own are found, case sensitive, in any script', () => {
  expect(holdsWords('Two benches then.', 'benches')).toBe(true);
  expect(holdsWords('Two Benches then.', 'benches')).toBe(false);
  expect(holdsWords('The workbenches are new.', 'benches')).toBe(false);
  expect(holdsWords('workbenches and benches', 'benches')).toBe(true);
  expect(holdsWords('Über uns', 'ber')).toBe(false);
  expect(holdsWords('C++ is it', 'C++')).toBe(true);
  expect(holdsWords('anything', ' ')).toBe(false);
});

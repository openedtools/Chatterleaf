import { describe, expect, test } from 'bun:test';
import { canListen, clipAt, clipsLength, isShort, shortVersion } from '../../src/lib/listen';
import type { AudioView, Segment } from '../../src/lib/types';

const line = (start: number, end: number | null): Segment => ({ id: `l${start}`, text: 'words', start, end, speaker_key: null, speaker_name: null }) as Segment;
const lines = Array.from({ length: 60 }, (_, i) => line(i * 10, i * 10 + 9));

describe('the short version', () => {
  test('a cited moment plays its whole line, from just before it', () => {
    expect(shortVersion(lines, '- Two **benches** [1:40].', [], 600)).toEqual([{ from: 99, to: 109, says: ['Two benches.'] }]);
  });

  test('moments follow the recording, near ones are one, and decisions are not told twice', () => {
    const summary = 'Agreed a swap [5:00].\n\n- Tap [1:50]\n- Benches [1:40]';
    const clips = shortVersion(lines, summary, [{ text: 'Benches!', at: 101 }, { text: 'Paint the shed', at: 200 }], 600);
    expect(clips.map((c) => [c.from, c.to, c.says])).toEqual([
      [99, 119, ['Benches', 'Tap']],
      [199, 209, ['Paint the shed']],
      [299, 309, ['Agreed a swap.']],
    ]);
    expect(clipsLength(clips)).toBe(40);
    expect(isShort(clips, 600)).toBe(true);
    expect(isShort(clips, 50)).toBe(false);
  });

  test('a brief line goes on into the next; a long speech starts at the time and is cut', () => {
    const [brief] = shortVersion([line(10, 12), line(13, 14), line(15, 30)], '- a [0:10]', [], 100);
    expect([brief.from, brief.to]).toEqual([9, 30]);
    const [long] = shortVersion([line(0, 500)], '- a [2:00]', [], 600);
    expect([long.from, long.to]).toEqual([119, 159]);
  });

  test('a time past the end, no times, and lines without an end', () => {
    expect(shortVersion(lines, '- a [59:00]', [], 600)).toEqual([]);
    expect(isShort(shortVersion(lines, 'Nothing cited.', [], 600), 600)).toBe(false);
    expect(shortVersion([line(595, null)], '- a [9:55]', [], 600)).toEqual([{ from: 594, to: 600, says: ['a'] }]);
  });

  test('which moment is playing', () => {
    const clips = [{ from: 10, to: 20, says: [] }, { from: 50, to: 60, says: [] }];
    expect([0, 15, 20, 55, 60].map((t) => clipAt(clips, t))).toEqual([0, 0, 1, 1, -1]);
  });
});

test('only a finished recording whose audio is here can be played', () => {
  const a: AudioView = { state: 'present', mode: 'audio', retention: null, expires_at: null, deleted_at: null, finalized: true, has_folder: true, elsewhere: false };
  expect(canListen(a)).toBe(true);
  for (const wrong of [{ state: 'deleted' }, { state: 'none' }, { mode: 'transcript_only' }, { finalized: false }, { has_folder: false }, { elsewhere: true }]) expect(canListen({ ...a, ...wrong })).toBe(false);
  expect(canListen(null)).toBe(false);
});

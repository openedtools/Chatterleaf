import { describe, expect, test } from 'bun:test';
import { foundText, numbered, stepShare, stepText } from '../../src/lib/whoSpoke';

// Plan AE6, work package 5: what the detection dialog says

describe('speaker detection words', () => {
  const at = (step: 'reading' | 'listening' | 'measuring' | 'grouping', done = 0, total = 0) => ({ meeting_id: 'meeting-pond-committee', step, done, total });

  test('progress says what is happening, with a share only when there is a count', () => {
    expect(stepText(null)).toBe('Starting\u2026');
    expect(stepText(at('reading'))).toBe('Reading the recording\u2026');
    expect(stepText(at('measuring', 6, 11))).toBe('Listening to the voices, line 6 of 11');
    expect(stepText(at('grouping'))).toBe('Grouping voices\u2026');
    expect(stepShare(at('measuring', 6, 12))).toBe(0.5);
    expect(stepShare(at('grouping'))).toBeNull();
  });

  test('what was found, and lines without times left alone', () => {
    expect(foundText({ speakers: 2, lines_labeled: 11, lines_total: 11 })).toBe('Found 2 speakers across 11 lines.');
    expect(foundText({ speakers: 1, lines_labeled: 1, lines_total: 3 })).toBe('Found one speaker across one line. 2 without times were left as they were.');
  });

  test('only numbered speakers can be split in two', () => {
    expect(numbered('S3')).toBe(true);
    expect(numbered('mic')).toBe(false);
    expect(numbered('system')).toBe(false);
  });
});

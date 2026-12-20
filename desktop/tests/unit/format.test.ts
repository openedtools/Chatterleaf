import { describe, expect, test } from 'bun:test';
import { clock, dayDate, languageReach, length, lineAt, shortDate, size, speakerColour, speakerLabel, stretches } from '../../src/lib/format';
import library from '../fixtures/library.json';
import type { Meeting } from '../../src/lib/types';

const utc = { locale: 'en-US', timeZone: 'UTC' };
const now = new Date('2026-12-19T12:00:00Z');

describe('format', () => {
  test('dates', () => {
    expect(shortDate('2026-11-12T10:00:00.000Z', now, utc)).toBe('Nov 12');
    expect(shortDate('2025-11-12T10:00:00.000Z', now, utc)).toBe('Nov 12, 2025');
    expect(dayDate('2026-11-12T10:00:00.000Z', now, utc)).toBe('Thursday, November 12');
    expect(shortDate(null, now, utc)).toBe('');
    expect(shortDate('garbage', now, utc)).toBe('');
  });

  test('clock and length', () => {
    expect(clock(0)).toBe('0:00');
    expect(clock(134)).toBe('2:14');
    expect(clock(3725)).toBe('1:02:05');
    expect(clock(null)).toBe('0:00');
    expect(length(1920)).toBe('32 min');
    expect(length(3900)).toBe('1 h 5 min');
    expect(length(20)).toBe('under a minute');
    expect(length(null)).toBe('');
  });

  test('speakers', () => {
    expect(speakerLabel({ speaker_key: 'S2', speaker_name: 'Priya' })).toBe('Priya');
    expect(speakerLabel({ speaker_key: 'S3', speaker_name: null })).toBe('Speaker 3');
    expect(speakerLabel({ speaker_key: 'mic', speaker_name: null })).toBe('Microphone');
    expect(speakerLabel({ speaker_key: null, speaker_name: null })).toBeNull();
    expect(speakerColour('S1')).toBe(1);
    expect(speakerColour('S9')).toBe(1);
    expect(speakerColour('custom')).toBeGreaterThanOrEqual(1);
  });

  test('who spoke when, and the line at a moment', () => {
    const m = (library.meetings as Record<string, Meeting>)['meeting-pond-committee'];
    const parts = stretches(m.segments, m.length_s);
    expect(parts).toHaveLength(11);
    expect(parts[0]).toMatchObject({ from: 0, label: 'Sam' });
    expect(parts.every((p) => p.from <= p.to && p.to <= 1)).toBe(true);
    expect(lineAt(m.segments, m.length_s!, 0.5)?.start).toBe(940);
    expect(stretches(m.segments, null)).toEqual([]);
  });
});

describe('model sizes and languages', () => {
  test('sizes in decimal units', () => {
    expect(size(32_152_673)).toBe('32 MB');
    expect(size(670_619_706)).toBe('671 MB');
    expect(size(1_624_555_275)).toBe('1.6 GB');
    expect(size(3_095_033_483)).toBe('3.1 GB');
    expect(size(0)).toBe('0 MB');
  });

  test('language reach', () => {
    expect(languageReach(null)).toBe('about 100 languages');
    expect(languageReach(['en'])).toBe('English only');
    expect(languageReach(['de', 'fr', 'en'])).toBe('3 European languages');
  });
});

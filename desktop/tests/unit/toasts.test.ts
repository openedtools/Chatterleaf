import { describe, expect, test } from 'bun:test';
import { MORE } from '../../src/lib/moreAbout';
import { SETTINGS } from '../../src/lib/settings';
import { takeDownload, toastsWanted, toastText } from '../../src/lib/toasts';

const e = (state: 'downloading' | 'ready' | 'failed' | 'cancelled', done = 0, message: string | null = null) => ({ model: 'm', state, done, total: 100, message });

describe('download notices', () => {
  test('one per model, and gone when cancelled', () => {
    let all = takeDownload([], 'speech', e('downloading', 10));
    all = takeDownload(all, 'speech', e('downloading', 55));
    expect(all).toHaveLength(1);
    expect(all[0].share).toBe(0.55);
    expect(takeDownload(all, 'speech', e('cancelled'))).toEqual([]);
  });

  test('hidden while it goes on, back when it ends or fails', () => {
    const hidden = takeDownload([], 'speech', e('downloading', 10)).map((t) => ({ ...t, hidden: true }));
    expect(takeDownload(hidden, 'speech', e('downloading', 20))[0].hidden).toBe(true);
    const failed = takeDownload(hidden, 'speech', e('failed', 20, 'No connection.'));
    expect(failed[0]).toMatchObject({ hidden: false, message: 'No connection.' });
    expect(toastText(failed[0], 'Parakeet')).toBe('Parakeet was not downloaded.');
    expect(toastText(takeDownload(hidden, 'speech', e('ready', 100))[0], 'Parakeet')).toBe('Parakeet is ready.');
  });

  test('not on the pages that show it themselves or stay calm', () => {
    expect(toastsWanted('/', null)).toBe(true);
    expect(toastsWanted('/settings/', 'general')).toBe(true);
    expect(toastsWanted('/settings/', 'transcription')).toBe(false);
    expect(toastsWanted('/welcome/', null)).toBe(false);
    expect(toastsWanted('/record/', null)).toBe(false);
  });
});

test('every "More about this" belongs to a setting', () => {
  const ids = new Set(SETTINGS.map((s) => s.id));
  expect(Object.keys(MORE).filter((id) => !ids.has(id))).toEqual([]);
});

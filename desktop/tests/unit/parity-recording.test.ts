import { describe, expect, test } from 'bun:test';
import { filled, levelWords, looksLikePicture, MOST_BYTES, offered, offerWords, pictureLines, refusal, withLine, withoutLine, withoutPictures } from '../../src/lib/parity-recording';
import { bundle } from '../../src/lib/copying';
import { folderName, type SyncStatus } from '../../src/lib/connections';

describe('the library offer on Home', () => {
  const found = { enabled: false, folder: null, suggested_folder: '/made/up/Chatterleaf' } as SyncStatus;
  test('is made for a library found while sync was never set up, once', () => {
    expect(offered(found, null)).toBe('/made/up/Chatterleaf');
    expect(offered(found, '/made/up/Chatterleaf')).toBeNull();
    expect(offered({ ...found, enabled: true }, null)).toBeNull();
    // Sync was on and turned off: the person knows about it
    expect(offered({ ...found, folder: '/made/up/Chatterleaf' }, null)).toBeNull();
    expect(offered({ ...found, suggested_folder: null }, null)).toBeNull();
    expect(offered(null, null)).toBeNull();
  });
  test('is made again when the iPhone has moved its library to iCloud', () => {
    const own = '/made/up/Library/Mobile Documents/iCloud~com~openedtools~notes/Documents';
    const moved = { ...found, enabled: true, folder: '/made/up/Chatterleaf', suggested_folder: own, icloud_folder: own } as SyncStatus;
    expect(offered(moved, null)).toBe(own);
    expect(offered(moved, '/made/up/Chatterleaf')).toBe(own);
    expect(offered(moved, own)).toBeNull();
    // Turned off by the person: Settings still says it, Home does not ask
    expect(offered({ ...moved, enabled: false }, null)).toBeNull();
  });
  test('names folders in iCloud Drive as Finder does', () => {
    expect(folderName('/made/up/Library/Mobile Documents/com~apple~CloudDocs/Chatterleaf')).toBe('iCloud Drive/Chatterleaf');
    expect(folderName('/made/up/Library/Mobile Documents/iCloud~com~openedtools~notes/Documents')).toContain('Chatterleaf\u2019s own folder');
    expect(folderName('/made/up/Shared/Chatterleaf')).toBe('/made/up/Shared/Chatterleaf');
  });
  test('says what joining does first', () => {
    const p = { found: true, to_add: 4, to_share: 1, to_combine: 0, leaves_current: false, downloading: false };
    expect(offerWords(p)).toBe('Joining it adds 4 meetings to this computer and shares 1 meeting from it.');
    expect(offerWords({ ...p, to_combine: 2 })).toBe('Joining it adds 4 meetings to this computer, shares 1 meeting from it and makes 2 folders with the same name into one.');
  });
});

describe('pictures in notes', () => {
  test('a picture goes on a line of its own after the cursor', () => {
    expect(withLine('Heron\nLunch', 2, '[image a1]')).toEqual({ text: 'Heron\n[image a1]\nLunch', at: 17 });
    expect(withLine('Heron', 5, '[image a1]')).toEqual({ text: 'Heron\n[image a1]\n', at: 17 });
    expect(withLine('', 0, '[image a1]')).toEqual({ text: '[image a1]\n', at: 11 });
    expect(withLine('Heron\n', 6, '[image a1]')).toEqual({ text: 'Heron\n[image a1]\n', at: 17 });
    expect(withLine('Heron\n\nLunch', 6, '[image a1]').text).toBe('Heron\n[image a1]\nLunch');
  });
  test('they are found, taken out, and only said to be there in copies', () => {
    const text = 'Heron\n  [image a1]\n[image pond life]\n[image b2]';
    expect(pictureLines(text)).toEqual(['[image a1]', '[image b2]']);
    expect(withoutLine(text, '[image a1]')).toBe('Heron\n[image pond life]\n[image b2]');
    expect(withoutPictures(text)).toBe('Heron\n  [image]\n[image pond life]\n[image]');
    const copy = bundle([{ title: 'Pond', created_at: null, segments: [], summary_markdown: null, notes_markdown: withoutPictures(text) }], null).text;
    expect(copy).toContain('[image]');
    expect(copy).not.toContain('a1');
  });
  test('other files and large ones are refused', () => {
    for (const type of ['image/png', 'image/jpeg', 'image/gif', 'image/webp']) expect(refusal({ type, size: MOST_BYTES })).toBeNull();
    expect(refusal({ type: 'image/png', size: MOST_BYTES + 1 })).toContain('20 MB');
    expect(refusal({ type: 'image/svg+xml', size: 10 })).toContain('Only PNG');
    expect(refusal({ type: '', size: 10 })).toContain('Only PNG');
    expect(looksLikePicture('/made/up/Pond.JPG')).toBe(true);
    expect(looksLikePicture('/made/up/Pond.wav')).toBe(false);
  });
});

test('a level fills its line as loudness is heard', () => {
  expect([null, 0, 0.001, 0.1, 1, 4].map(filled)).toEqual([0, 0, 0, 67, 100, 100]);
  expect([null, 0, 0.01, 0.1, 1].map(levelWords)).toEqual(['Not open', 'Silent', 'Quiet', 'Good', 'Very loud']);
});

import { describe, expect, test } from 'bun:test';
import { buildLatest } from '../../scripts/make-latest-json.mjs';

const input = {
  version: '0.9.0',
  notes: '- A tidier live transcript\n',
  pubDate: '2026-12-03T10:00:00.000Z',
  mac: { file: 'Chatterleaf-0.9.0-mac-arm64.app.tar.gz', signature: 'MACSIG\n' },
  win: { file: 'Chatterleaf-0.9.0-windows-x64-setup.exe', signature: 'WINSIG\n' },
};

describe('latest.json for the in-app updater', () => {
  test('names the version, notes, date and one entry per platform', () => {
    const out = buildLatest(input);
    expect(out.version).toBe('0.9.0');
    expect(out.notes).toBe('- A tidier live transcript');
    expect(out.pub_date).toBe('2026-12-03T10:00:00.000Z');
    expect(Object.keys(out.platforms).sort()).toEqual(['darwin-aarch64', 'windows-x86_64']);
    expect(out.platforms['darwin-aarch64']).toEqual({
      signature: 'MACSIG',
      url: 'https://github.com/openedtools/Quire/releases/download/v0.9.0/Chatterleaf-0.9.0-mac-arm64.app.tar.gz',
    });
    expect(out.platforms['windows-x86_64'].url).toBe('https://github.com/openedtools/Quire/releases/download/v0.9.0/Chatterleaf-0.9.0-windows-x64-setup.exe');
  });
  test('holds no home-folder path', () => {
    expect(JSON.stringify(buildLatest(input))).not.toMatch(/\/Users\/|C:\\\\/);
  });
  test('refuses a bad version or a missing signature', () => {
    expect(() => buildLatest({ ...input, version: 'v0.9' })).toThrow();
    expect(() => buildLatest({ ...input, win: { file: 'x', signature: ' ' } })).toThrow();
  });
});

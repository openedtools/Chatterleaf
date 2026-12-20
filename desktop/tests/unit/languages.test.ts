import { describe, expect, test } from 'bun:test';
import { AUTO, languageAdvice, languageForEngine, readLanguage, writeLanguage } from '../../src/lib/languages';

function store() {
  const m = new Map<string, string>();
  return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v), m };
}

describe('the language of a recording', () => {
  test('is remembered under the earlier app key, and anything unknown reads as automatic', () => {
    const s = store();
    expect(readLanguage(s)).toBe(AUTO);
    writeLanguage('de', s);
    expect(s.m.get('primaryLanguage')).toBe('de');
    expect(readLanguage(s)).toBe('de');
    s.m.set('primaryLanguage', 'auto-translate');
    expect(readLanguage(s)).toBe(AUTO);
    writeLanguage('xx', s);
    expect(readLanguage(s)).toBe(AUTO);
  });

  test('Parakeet is never told a language; Whisper is, unless automatic', () => {
    expect(languageForEngine('de', 'parakeet')).toBeNull();
    expect(languageForEngine('de', 'whisper')).toBe('de');
    expect(languageForEngine(AUTO, 'whisper')).toBeNull();
  });

  test('a language the model does not know recommends Whisper', () => {
    const european = ['en', 'de', 'fr'];
    expect(languageAdvice(AUTO, 'parakeet', european)).toBeNull();
    expect(languageAdvice('ja', 'parakeet', european)).toContain('does not know Japanese');
    expect(languageAdvice('de', 'parakeet', european)).toContain('finds the language by itself');
    expect(languageAdvice('ja', 'whisper', null)).toBeNull();
  });
});

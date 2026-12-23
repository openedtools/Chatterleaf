import { describe, expect, test } from 'bun:test';
import { parseInline } from '../../src/lib/markdown';
import { noteMatcher, plainWords, telling } from '../../src/lib/noteLines';
import { costGuide, costText, priceOf } from '../../src/lib/prices';
import { defaultLanguage, findLanguages, keepHere, languageToSend, recentLanguages, rememberLanguage, setDefaultLanguage } from '../../src/lib/summaryLanguage';

function store() {
  const m = new Map<string, string>();
  return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v), removeItem: (k: string) => void m.delete(k), m };
}

describe('the lines of a summary that come from the notes', () => {
  const notes = '- Benches: look for sturdy ones\n- Seed swap 8 March, book the shed\n- Tap\n';
  const from = noteMatcher(notes)!;

  test('are found whatever the marks, the case and the words between', () => {
    expect(from('Look for **sturdy** benches by the pond.')).toBe(true);
    expect(from('[ ] Lou books the shed for the seed swap on 8 March')).toBe(true);
  });

  test('and the rest are the model’s', () => {
    expect(from('Priya arranges the tap repair.')).toBe(false);
    expect(from('The seed trays are in the greenhouse.')).toBe(false);
    expect(from('')).toBe(false);
  });

  test('a long note cut to its point still counts', () => {
    const long = noteMatcher('- Seed swap: 8 March, book the shed and add it to the calendar.')!;
    expect(long('**Lou**: Organise the seed swap for 8 March.')).toBe(true);
    expect(long('Lou has the key to the shed.')).toBe(false);
  });

  test('one word, or no notes, is too little to go by', () => {
    expect(noteMatcher('Tap')).toBeNull();
    expect(noteMatcher('  ')).toBeNull();
    expect(noteMatcher(null)).toBeNull();
    expect(noteMatcher('We will do that, and this')).toBeNull();
  });

  test('works in languages written without spaces', () => {
    const jp = noteMatcher('池のそばにベンチを二つ')!;
    expect(jp('池のそばにベンチを二つ置くことにした。')).toBe(true);
    expect(jp('蛇口の修理を頼む。')).toBe(false);
  });

  test('times are left out', () => {
    expect([...telling('- [ ] Two benches [7:10]')]).toEqual(['two', 'bench']);
    expect(plainWords(parseInline('**Sam** orders benches [7:10]')).trim()).toBe('Sam orders benches');
  });
});

describe('about what a summary costs', () => {
  test('is said to one figure', () => {
    expect(costText(0.0004)).toBe('under $0.001');
    expect(costText(0.00221)).toBe('about $0.002');
    expect(costText(0.0096)).toBe('about $0.01');
    expect(costText(0.0442)).toBe('about $0.04');
    expect(costText(0.13)).toBe('about $0.1');
    expect(costText(2.4)).toBe('about $2');
  });

  test('a dated name has its family’s price, an unknown one none', () => {
    expect(priceOf('openai', 'gpt-5.4-mini-2026-07-18')?.id).toBe('gpt-5.4-mini');
    expect(priceOf('claude', 'claude-haiku-4-5-20261001')?.id).toBe('claude-haiku-4-5');
    expect(priceOf('gemini', 'models/gemini-2.5-flash-lite')?.id).toBe('gemini-2.5-flash-lite');
    expect(priceOf('openai', 'gpt-4o')).toBeNull();
    expect(costGuide('ollama', 'llama3.2')).toBeNull();
  });

  test('offers the suggested model, and says when it is the one chosen', () => {
    expect(costGuide('claude', 'claude-opus-5-5')).toMatchObject({ chosen: null, same: false, suggested: { id: 'claude-haiku-5-5', cost: 'about $0.002' } });
    expect(costGuide('openai', 'gpt-6-luna')?.same).toBe(true);
    expect(costGuide('gemini', '')?.note).toContain('free tier');
  });
});

describe('the language of summaries', () => {
  test('a meeting’s own comes before the default, and automatic can be its own', () => {
    const s = store();
    expect(languageToSend('m1', s)).toBeNull();
    setDefaultLanguage('de', s);
    expect(languageToSend('m1', s)).toBe('de');
    keepHere('m1', 'auto', s);
    expect(languageToSend('m1', s)).toBe('auto');
    keepHere('m1', null, s);
    setDefaultLanguage(null, s);
    expect(s.m.size).toBe(0);
    s.m.set('summaryLanguageDefault', 'a made-up one');
    expect(defaultLanguage(s)).toBeNull();
  });

  test('remembers the last few, each once, and finds by the start of the name', () => {
    const s = store();
    for (const c of ['de', 'fr', 'ko', 'es', 'ja', 'de']) rememberLanguage(c, s);
    expect(recentLanguages(s)).toEqual(['de', 'ja', 'es', 'ko']);
    expect(findLanguages('', recentLanguages(s)).slice(0, 5).map((l) => l.code)).toEqual(['de', 'ja', 'es', 'ko', 'ar']);
    expect(findLanguages('jap').map((l) => l.code)).toEqual(['ja']);
    s.m.set('summaryLanguageRecents', 'not json');
    expect(recentLanguages(s)).toEqual([]);
  });
});

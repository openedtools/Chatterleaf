import { describe, expect, test } from 'bun:test';
import { privacySentence, RETENTION_CHOICES, searchSettings, sectionsWith, sentenceText, SETTINGS, SECTIONS } from '../../src/lib/settings';

describe('settings search', () => {
  test('finds by name first, then by explanation and other words', () => {
    expect(searchSettings('micro')[0].id).toBe('microphone');
    expect(searchSettings('delete')[0].id).toBe('retention');
    expect(searchSettings('API KEY').map((s) => s.id)).toContain('summary-model');
    expect(searchSettings('Zoom meeting')).toEqual([]);
    expect(searchSettings('zoom')[0].id).toBe('system-audio');
    expect(searchSettings('   ')).toEqual([]);
  });

  test('every typed word has to match the start of a word', () => {
    expect(searchSettings('phone').map((s) => s.id)).not.toContain('microphone');
    expect(searchSettings('keep rec').map((s) => s.id)).toEqual(['retention']);
  });

  test('a section name finds its settings, and the sections with matches are known', () => {
    const about = searchSettings('about');
    expect(about.map((s) => s.id)).toEqual(expect.arrayContaining(['version', 'updates', 'licence']));
    expect([...sectionsWith(searchSettings('folder'))].sort()).toEqual(['library']);
  });

  test('every setting has a known section, a name and one line', () => {
    const ids = new Set(SECTIONS.map((s) => s.id));
    for (const s of SETTINGS) {
      expect(ids.has(s.section)).toBe(true);
      expect(s.label.length).toBeGreaterThan(0);
      expect(s.hint.endsWith('.')).toBe(true);
    }
    expect(new Set(SETTINGS.map((s) => s.id)).size).toBe(SETTINGS.length);
  });
});

describe('the privacy sentence', () => {
  const base = { provider: null, providerLabel: null, providerCloud: false, allowCloud: false, retention: 'keep' };

  test('nothing set up, everything local', () => {
    expect(sentenceText(privacySentence(base))).toBe(
      'Speech is turned into text on this computer, summaries are not set up yet, recordings are kept until you delete them, and nothing is sent to cloud services.',
    );
  });

  test('a cloud model names the company the transcript goes to', () => {
    const parts = privacySentence({ ...base, provider: 'claude', providerLabel: 'Claude', providerCloud: true, allowCloud: true, retention: 'd7' });
    expect(sentenceText(parts)).toBe(
      'Speech is turned into text on this computer, summaries are written by Claude, so the transcript goes to Anthropic, recordings keep their audio for 7 days, and cloud services are allowed.',
    );
    expect(parts.filter((p) => p.setting).map((p) => p.setting)).toEqual(['speech-model', 'summary-model', 'retention', 'cloud']);
  });

  test('a cloud model with cloud off sends nothing', () => {
    const text = sentenceText(privacySentence({ ...base, provider: 'openai', providerLabel: 'OpenAI', providerCloud: true, retention: 'off' }));
    expect(text).toContain('summaries wait until cloud services are allowed');
    expect(text).toContain('audio is deleted once the transcript is saved');
  });

  test('the retention choices start with keeping everything and use the stored names', () => {
    expect(RETENTION_CHOICES.map((c) => c.value)).toEqual(['keep', 'd30', 'd14', 'd7', 'h24', 'off']);
  });
});

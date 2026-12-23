import { describe, expect, test } from 'bun:test';
import { CLOUD_ASK, isLoopback, privacySentence, RETENTION_CHOICES, searchSettings, sectionsWith, sentenceText, SETTINGS, SECTIONS } from '../../src/lib/settings';
import { sendsSound } from '../../src/lib/speechPrices';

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
    // The second is in the Recording section
    expect(searchSettings('keep rec').map((s) => s.id)).toEqual(['retention', 'keep-model-ready']);
  });

  test('a section name finds its settings, and the sections with matches are known', () => {
    const about = searchSettings('about');
    expect(about.map((s) => s.id)).toEqual(expect.arrayContaining(['version', 'updates', 'licence']));
    expect([...sectionsWith(searchSettings('folder'))].sort()).toEqual(['connections', 'library', 'recording']);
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
  const base = { provider: null, providerLabel: null, providerCloud: false, allowCloud: false, retention: 'keep', endpoint: null, loaded: true };

  test('nothing set up, everything local', () => {
    expect(sentenceText(privacySentence(base))).toBe(
      'Speech is turned into text on this computer, summaries are not set up yet, recordings are kept until you delete them, and nothing is sent to cloud services.',
    );
  });

  test('a cloud model names the company the transcript goes to', () => {
    const parts = privacySentence({ ...base, provider: 'claude', providerLabel: 'Claude', providerCloud: true, allowCloud: true, retention: 'd7' });
    expect(sentenceText(parts)).toBe(
      'Speech is turned into text on this computer, summaries, names, Ask and the transcript check use Claude, so the transcript goes to Anthropic, recordings keep their audio for 7 days, and cloud services are allowed.',
    );
    expect(parts.filter((p) => p.setting).map((p) => p.setting)).toEqual(['speech-model', 'summary-model', 'retention', 'cloud']);
  });

  test('with Soniox in use the sentence says where the sound goes', () => {
    const parts = privacySentence({ ...base, allowCloud: true, soundTo: 'Soniox' });
    expect(sentenceText(parts)).toStartWith('The sound of live recordings goes to Soniox to be turned into text, ');
    expect(parts.find((p) => p.setting)?.setting).toBe('live-service');
    expect(sendsSound({ chosen: 'soniox', has_key: true, allow_cloud: true })).toBe(true);
    for (const v of [null, { chosen: null, has_key: true, allow_cloud: true }, { chosen: 'soniox', has_key: false, allow_cloud: true }, { chosen: 'soniox', has_key: true, allow_cloud: false }]) expect(sendsSound(v)).toBe(false);
  });

  test('a cloud model with cloud off sends nothing', () => {
    const text = sentenceText(privacySentence({ ...base, provider: 'openai', providerLabel: 'OpenAI', providerCloud: true, retention: 'off' }));
    expect(text).toContain('summaries wait until cloud services are allowed');
    expect(text).toContain('audio is deleted once the transcript is saved, unless speakers are still to be found or there is no transcript');
  });

  test('a model server on another computer is said to receive the transcript, even with cloud off', () => {
    for (const endpoint of ['http://192.168.1.20:11434', 'http://models.example.test/v1', 'http://[fd00::5]:8080']) {
      const text = sentenceText(privacySentence({ ...base, provider: 'ollama', providerLabel: 'Ollama', endpoint }));
      expect(text).toContain('so the transcript leaves this computer');
      expect(text).not.toContain('nothing is sent');
    }
    const local = sentenceText(privacySentence({ ...base, provider: 'ollama', providerLabel: 'Ollama', endpoint: 'http://localhost:11434' }));
    expect(local).toContain('summaries are written on this computer');
    expect(local).toContain('nothing is sent to cloud services');
  });

  test('an Ollama model that runs in its cloud is never said to be on this computer', () => {
    const ollama = { ...base, provider: 'ollama', providerLabel: 'Ollama', endpoint: 'http://localhost:11434', modelInCloud: true };
    const on = sentenceText(privacySentence({ ...ollama, allowCloud: true }));
    expect(on).toContain("a model in Ollama\u2019s cloud, so the transcript goes there");
    expect(on).toContain('cloud services are allowed.');
    const off = sentenceText(privacySentence(ollama));
    expect(off).toContain('summaries wait until cloud services are allowed');
    for (const text of [on, off]) expect(text).not.toContain('summaries are written on this computer');
  });

  test('loopback addresses are the only ones counted as this computer', () => {
    for (const a of ['http://localhost:11434', 'http://127.0.0.1:8080/v1', 'http://[::1]:1234', 'http://models.localhost', 'http://127.4.5.6']) expect(isLoopback(a)).toBe(true);
    for (const a of ['http://192.168.0.2', 'http://localhost.example.com', 'not a url', '', 'http://10.0.0.1']) expect(isLoopback(a)).toBe(false);
  });

  test('settings that could not be read are never described as safe', () => {
    const text = sentenceText(privacySentence({ ...base, loaded: false }));
    expect(text).toBe('Your privacy settings could not be read, so this summary is not shown. Each setting below says what it does.');
  });

  test('the retention choices start with keeping everything and use the stored names', () => {
    expect(RETENTION_CHOICES.map((c) => c.value)).toEqual(['keep', 'd30', 'd14', 'd7', 'h24', 'off']);
  });
});

describe('what turning cloud services on allows', () => {
  const said = CLOUD_ASK.join(' ');

  test('names and summaries made by themselves are not hidden behind "when you ask"', () => {
    expect(said).not.toContain('choose one and ask');
    expect(said).toMatch(/by itself.*recording ends/);
    expect(said).toContain('Name meetings automatically');
  });

  test('everything that sends a transcript or sound is named', () => {
    for (const part of ['summary', 'name', 'answer', 'topics', 'transcript check', 'Soniox']) expect(said).toContain(part);
  });
});

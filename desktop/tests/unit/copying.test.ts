import { describe, expect, test } from 'bun:test';
import {
  bundle,
  cleanName,
  COPY_OPTIONS_KEY,
  exampleLine,
  forAnotherAI,
  meetingFileName,
  paragraphs,
  readCopyOptions,
  REFERENCE_ONLY,
  transcriptText,
  writeCopyOptions,
} from '../../src/lib/copying';
import type { Segment } from '../../src/lib/types';

const seg = (start: number, end: number, name: string | null, text: string): Segment => ({ id: `l${start}`, text, start, end, speaker_key: name ? 'S1' : null, speaker_name: name });

const pond = {
  title: 'Pond committee',
  created_at: '2026-11-12T10:00:00.000Z',
  summary_markdown: '- Two benches',
  notes_markdown: '- Benches: sturdy',
  segments: [seg(0, 3, 'Sam', 'Right, shall we start?'), seg(4, 6, 'Sam', 'Benches first.'), seg(9, 12, 'Priya', 'Two, by the pond.'), seg(75, 78, 'Priya', 'And the tap.')],
};
const zone = { locale: 'en-GB', timeZone: 'UTC' };

function store() {
  const m = new Map<string, string>();
  return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v), m };
}

describe('copying a transcript', () => {
  test('choices are remembered; anything unreadable falls back to all on', () => {
    const s = store();
    expect(readCopyOptions(s)).toEqual({ timestamps: true, speakers: true, heading: true, paragraphs: true });
    writeCopyOptions({ timestamps: false, speakers: true, heading: false, paragraphs: true }, s);
    expect(readCopyOptions(s).timestamps).toBe(false);
    s.m.set(COPY_OPTIONS_KEY, '{nonsense');
    expect(readCopyOptions(s).timestamps).toBe(true);
  });

  test('one speaker with short pauses reads as one paragraph', () => {
    const p = paragraphs(pond.segments);
    expect(p.map((x) => x.text)).toEqual(['Right, shall we start? Benches first.', 'Two, by the pond.', 'And the tap.']);
    expect(p[0].start).toBe(0);
  });

  test('with every choice, and with none', () => {
    expect(transcriptText(pond, { timestamps: true, speakers: true, heading: true, paragraphs: true }, zone)).toBe(
      '# Pond committee\nThursday, 12 November 2026 at 10:00\n\n[0:00] Sam: Right, shall we start? Benches first.\n\n[0:09] Priya: Two, by the pond.\n\n[1:15] Priya: And the tap.',
    );
    expect(transcriptText(pond, { timestamps: false, speakers: false, heading: false, paragraphs: false })).toBe('Right, shall we start?\nBenches first.\nTwo, by the pond.\nAnd the tap.');
    expect(exampleLine({ timestamps: true, speakers: true, heading: false, paragraphs: false })).toBe('[1:15] Sam: Two benches by the pond, then.');
  });

  test('for another AI: the prompt, the notes, the transcript and the word count', () => {
    const { text, words } = forAnotherAI(pond, pond.notes_markdown, zone);
    expect(text.indexOf('<my_notes>')).toBeLessThan(text.indexOf('<transcript>'));
    expect(text.indexOf(REFERENCE_ONLY)).toBeLessThan(text.indexOf('<my_notes>'));
    expect(text).toContain('- Benches: sturdy');
    expect(text).toContain('[0:09] Priya: Two, by the pond.');
    expect(words).toBe(text.split(/\s+/).filter(Boolean).length);
    expect(forAnotherAI(pond, '  ').text).not.toContain('<my_notes>');
  });

  test('a bundle is oldest first, says it is reference only, and parts meetings with a rule', () => {
    const older = { ...pond, title: 'Seed swap', created_at: '2026-10-01T09:00:00.000Z', summary_markdown: null, notes_markdown: null };
    const { text } = bundle([pond, older], 'Garden Club');
    expect(text.startsWith(`2 meetings from my folder \u201cGarden Club\u201d, oldest first. ${REFERENCE_ONLY}`)).toBe(true);
    expect(text.indexOf('# Seed swap')).toBeLessThan(text.indexOf('# Pond committee'));
    expect(text).toContain('\n---\n\n# Pond committee');
    expect(text).toContain('## My notes\n\n- Benches: sturdy');
    expect(text).toContain('**Priya** [0:09] Two, by the pond.');
    expect(bundle([pond], null).text.startsWith('One of my meetings.')).toBe(true);
  });

  test('file names keep to what every system takes', () => {
    expect(cleanName('Pond: "plan" #2 / [draft]?')).toBe('Pond plan 2 draft');
    expect(cleanName('...')).toBe('Meeting');
    expect(cleanName('x'.repeat(200))).toHaveLength(80);
    expect(meetingFileName({ title: 'Pond committee', created_at: null })).toBe('Pond committee.md');
  });
});

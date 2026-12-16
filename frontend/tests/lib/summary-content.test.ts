import { describe, expect, test } from 'bun:test';
import { hasVisibleSummaryContent, isOwnSummary, parseSummaryContent, pastedMarkdown } from '../../src/lib/summary-content';

describe('summary content validation', () => {
  test('accepts visible markdown and rejects whitespace or reasoning markers', () => {
    expect(hasVisibleSummaryContent({ markdown: '# Summary\nVisible' })).toBe(true);
    expect(hasVisibleSummaryContent({ markdown: '   ' })).toBe(false);
    expect(hasVisibleSummaryContent({ markdown: '<think>private</think>' })).toBe(false);
    expect(hasVisibleSummaryContent({
      markdown: '<thinking class="internal">private</thinking>',
    })).toBe(false);
    expect(hasVisibleSummaryContent({ markdown: '<thinker>Visible</thinker>' })).toBe(true);
  });

  test('validates BlockNote and legacy summary content', () => {
    expect(hasVisibleSummaryContent({ summary_json: [] })).toBe(false);
    expect(hasVisibleSummaryContent({
      summary_json: [{ content: [{ type: 'text', text: 'Visible' }] }],
    })).toBe(true);
    expect(hasVisibleSummaryContent({
      Decisions: { blocks: [{ content: '   ' }] },
    })).toBe(false);
    expect(hasVisibleSummaryContent({
      Decisions: { blocks: [{ content: 'Ship it' }] },
    })).toBe(true);
  });

  test('parses one historical double-encoded payload', () => {
    expect(parseSummaryContent('{"markdown":"Visible"}')).toEqual({ markdown: 'Visible' });
    expect(parseSummaryContent('{not json')).toBeNull();
  });
});

describe('a summary pasted from another AI', () => {
  test('loses a code fence around the whole answer, and only that', () => {
    expect(pastedMarkdown('\n```markdown\r\n# Notes\r\n- One\r\n```\n')).toBe('# Notes\n- One');
    expect(pastedMarkdown('# Notes\n\n```\ncode\n```')).toBe('# Notes\n\n```\ncode\n```');
    expect(pastedMarkdown('```\na\n```\ntext\n```\nb\n```')).toBe('```\na\n```\ntext\n```\nb\n```');
    expect(pastedMarkdown('  plain words ')).toBe('plain words');
  });
  test('is known to be the person\'s own', () => {
    expect(isOwnSummary({ markdown: 'x', pasted: true })).toBe(true);
    expect(isOwnSummary({ markdown: 'x' })).toBe(false);
    expect(isOwnSummary(null)).toBe(false);
  });
});

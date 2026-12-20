import { describe, expect, test } from 'bun:test';
import { parseBlocks, parseInline, sectionKind, sections } from '../../src/lib/markdown';

describe('markdown', () => {
  test('reads headings, paragraphs and lists', () => {
    const blocks = parseBlocks('Intro line\nstill intro\n\n## Decisions\n\n- One\n- Two\n  more of two\n\n1. First\n2. Second');
    expect(blocks.map((b) => b.kind)).toEqual(['paragraph', 'heading', 'list', 'list']);
    expect(blocks[0]).toEqual({ kind: 'paragraph', children: [{ kind: 'text', text: 'Intro line still intro' }] });
    const bullets = blocks[2];
    expect(bullets.kind === 'list' && bullets.items.map((i) => i.children)).toEqual([[{ kind: 'text', text: 'One' }], [{ kind: 'text', text: 'Two more of two' }]]);
    expect(blocks[3].kind === 'list' && blocks[3].ordered).toBe(true);
  });

  test('reads task boxes', () => {
    const [list] = parseBlocks('- [ ] **Sam**: benches\n- [x] Tap');
    expect(list.kind === 'list' && list.items.map((i) => [i.task, i.done])).toEqual([[true, false], [true, true]]);
    expect(list.kind === 'list' && list.items[0].children[0]).toEqual({ kind: 'strong', children: [{ kind: 'text', text: 'Sam' }] });
  });

  test('inline bold, italic, code; links keep only their text; snake_case stays plain', () => {
    expect(parseInline('a **b** *c* `d` [e](https://example.com) f_g_h')).toEqual([
      { kind: 'text', text: 'a ' },
      { kind: 'strong', children: [{ kind: 'text', text: 'b' }] },
      { kind: 'text', text: ' ' },
      { kind: 'em', children: [{ kind: 'text', text: 'c' }] },
      { kind: 'text', text: ' ' },
      { kind: 'code', text: 'd' },
      { kind: 'text', text: ' ' },
      { kind: 'text', text: 'e' },
      { kind: 'text', text: ' f_g_h' },
    ]);
  });

  test('HTML in a note stays text', () => {
    expect(parseBlocks('<img src=x onerror=alert(1)>')).toEqual([{ kind: 'paragraph', children: [{ kind: 'text', text: '<img src=x onerror=alert(1)>' }] }]);
  });

  test('cuts a summary at its headings and names the parts', () => {
    const parts = sections(parseBlocks('Lead\n\n## Decisions\n- A\n\n## Action items\n- [ ] B\n\n## Other\nText'));
    expect(parts.map((p) => p.title)).toEqual([null, 'Decisions', 'Action items', 'Other']);
    expect(parts.map((p) => sectionKind(p.title))).toEqual(['other', 'decisions', 'actions', 'other']);
    expect(sectionKind('Next steps')).toBe('actions');
  });
});

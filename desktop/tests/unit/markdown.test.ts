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

test('times in brackets become moments of the meeting; a link in brackets stays a link', () => {
  expect(parseInline('Two benches [7:10] and [at 1:02:03]')).toEqual([
    { kind: 'text', text: 'Two benches ' },
    { kind: 'time', text: '7:10', at: 430 },
    { kind: 'text', text: ' and ' },
    { kind: 'time', text: '1:02:03', at: 3723 },
  ]);
  expect(parseInline('[7:10](https://example.com)')).toEqual([{ kind: 'text', text: '7:10' }]);
  expect(sectionKind('Entscheidungen')).toBe('decisions');
});


test('answers across meetings cite "[M2 7:10]" and "[M2]"; other brackets stay text', () => {
  expect(parseInline('At the pond [M2 15:03], see [M1]; not [M] or [x]')).toEqual([
    { kind: 'text', text: 'At the pond ' },
    { kind: 'time', text: 'M2 15:03', at: 903, source: 2 },
    { kind: 'text', text: ', see ' },
    { kind: 'time', text: 'M1', at: null, source: 1 },
    { kind: 'text', text: '; not [M] or [x]' },
  ]);
});

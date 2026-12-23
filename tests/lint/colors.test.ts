import { describe, expect, test } from 'bun:test';
// @ts-ignore plain ES module without types
import { findColours, findDesktopColours, inScope } from '../../scripts/lint/colors.mjs';

describe('colours in desktop/src', () => {
  const texts = (hits: { text: string }[]) => hits.map((h) => h.text.slice(0, 4));

  test('its UI source is in scope, tests are not', () => {
    expect(inScope('desktop/src/components/PaperLeaf.tsx')).toBe(true);
    expect(inScope('desktop/src/app/globals.css')).toBe(true);
    expect(inScope('desktop/tests/ui/mock-core.ts')).toBe(false);
  });

  test('refuses hex and rgb() or hsl() with numbers; tokens with an alpha pass', () => {
    const hits = findDesktopColours('a { color: #fff; }\nb { fill: rgb(0 0 0 / 0.3); }\nc { color: hsl(10 20% 30%); }');
    expect(texts(hits)).toEqual(['#fff', 'rgb(', 'hsl(']);
    expect(hits.map((h: { line: number }) => h.line)).toEqual([1, 2, 3]);
    expect(findDesktopColours("style={{ fill: 'rgb(var(--shadow) / 0.3)' }}\nborder: 1px solid rgb(var(--line));")).toEqual([]);
  });

  test("only the tokens file's own definition lines may hold a colour's value", () => {
    const css = ':root {\n  --paper: 250 246 238; /* #FAF6EE */\n}\n.a { background: #FAF6EE; }';
    expect(findDesktopColours(css, { tokens: true }).map((h: { line: number }) => h.line)).toEqual([4]);
    expect(findColours('desktop/src/app/globals.css', css).map((h: { line: number }) => h.line)).toEqual([4]);
    expect(findColours('desktop/src/app/page.tsx', css).map((h: { line: number }) => h.line)).toEqual([2, 4]);
  });
});

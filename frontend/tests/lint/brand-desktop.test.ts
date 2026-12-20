import { describe, expect, test } from 'bun:test';
// @ts-ignore plain ES module without types
import { findDesktopProblems } from '../../scripts/lint/desktop.mjs';

describe('findDesktopProblems', () => {
  test("finds the earlier product's name in the new app, with no exceptions", () => {
    const hits = findDesktopProblems('fine\nMeetily');
    expect(hits.map((h: { line: number; kind: string }) => [h.line, h.kind])).toEqual([[2, 'earlier product name']]);
  });

  test("finds code that reaches into the old app, but allows its schema files", () => {
    const hits = findDesktopProblems("import x from '../../frontend/src/lib/a';\nPath::new(\"../../frontend/src-tauri/migrations\")\nuse frontend/src-tauri/src/x");
    expect(hits.map((h: { line: number }) => h.line)).toEqual([1, 3]);
  });
});

describe('findDesktopProblems in Markdown', () => {
  test('may name the old folders, never the earlier product', () => {
    const hits = findDesktopProblems('see frontend/src/app\nMeetily', { code: false });
    expect(hits.map((h: { line: number }) => h.line)).toEqual([2]);
  });
});

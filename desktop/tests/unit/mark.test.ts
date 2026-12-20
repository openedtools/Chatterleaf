import { expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
// @ts-expect-error a plain script without types
import { generate, SOURCE, TARGET } from '../../scripts/mark.mjs';

test('the leaf is up to date with the brand mark (run: bun run mark)', () => {
  expect(readFileSync(TARGET, 'utf8')).toBe(generate(readFileSync(SOURCE, 'utf8')));
});

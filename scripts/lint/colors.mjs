// Colours come only from the tokens at the top of desktop/src/app/globals.css (R G B numbers, used as
// rgb(var(--name) / alpha), spec F-UI-1, F-UI-7, AC-UI-2). Anywhere else in desktop/src a hex colour
// or an rgb()/hsl() with numbers is refused.
// Usage: node scripts/lint/colors.mjs
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { isMain, repoRoot, trackedFiles } from './lib.mjs';

export function inScope(file) {
  return /^desktop\/src\/.*\.(tsx?|jsx?|css)$/.test(file);
}

export const DESKTOP_TOKENS = 'desktop/src/app/globals.css';
const TOKEN_LINE = /^\s*--[a-z0-9-]+\s*:/;
const HEX = /(?<![\w&/])#(?:[\da-f]{8}|[\da-f]{6}|[\da-f]{3,4})(?![\w-])/gi;
const LITERAL = /\b(?:rgba?|hsla?)\(\s*[\d.]/g;

/** Raw colours in one desktop/ file: hex anywhere, or rgb()/hsl() with numbers. In the tokens file
 * a token's own definition line may hold its value and a hex comment. */
export function findDesktopColours(text, { tokens = false } = {}) {
  const hits = [];
  text.split(/\r?\n/).forEach((line, i) => {
    if (tokens && TOKEN_LINE.test(line)) return;
    for (const m of line.matchAll(HEX)) hits.push({ line: i + 1, text: m[0] });
    for (const m of line.matchAll(LITERAL)) hits.push({ line: i + 1, text: line.slice(m.index, m.index + 24) });
  });
  return hits;
}

/** The colour problems of any file in scope */
export const findColours = (file, text) => findDesktopColours(text, { tokens: file === DESKTOP_TOKENS });

if (isMain(import.meta.url)) {
  const root = repoRoot();
  const failures = [];
  for (const file of trackedFiles(root).filter(inScope)) {
    for (const hit of findColours(file, readFileSync(path.join(root, file), 'utf8'))) {
      failures.push(`${file}:${hit.line}: ${hit.text}`);
    }
  }
  if (failures.length) {
    console.error('colors: FAILED (use a token: rgb(var(--name)))');
    for (const f of failures) console.error(`  ${f}`);
    process.exit(1);
  }
  console.log('colors: ok (no colours outside the tokens in globals.css)');
}

// Fails on raw Tailwind palette classes (gray-600, blue-50, white ...) or hex colours in the
// UI source. Colours come only from src/styles/tokens.css (spec F-UI-1, F-UI-7, AC-UI-2).
// The new desktop app (desktop/, plan AE) has no Tailwind: its colours are the R G B tokens defined
// at the top of desktop/src/app/globals.css, used as rgb(var(--name) / alpha). Anywhere else in
// desktop/src a hex colour or an rgb()/hsl() with numbers is refused.
// Usage: node scripts/lint/colors.mjs
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { isMain, repoRoot, trackedFiles } from './lib.mjs';
import { RAW, findHex } from '../codemod/palette.mjs';

const SCOPE = /^frontend\/src\/.*\.(tsx?|jsx?|css)$/;
const ALLOWED = new Set(['frontend/src/styles/tokens.css']);

/** Returns [{ line, text }] for each raw colour use in one file's text. */
export function findRawColours(text) {
  const hits = [];
  text.split(/\r?\n/).forEach((line, i) => {
    for (const m of line.matchAll(RAW)) hits.push({ line: i + 1, text: m[0] });
    for (const h of findHex(line)) hits.push({ line: i + 1, text: h });
  });
  return hits;
}

export function inScope(file) {
  return (SCOPE.test(file) && !ALLOWED.has(file)) || DESKTOP_SCOPE.test(file);
}

const DESKTOP_SCOPE = /^desktop\/src\/.*\.(tsx?|jsx?|css)$/;
export const DESKTOP_TOKENS = 'desktop/src/app/globals.css';
const TOKEN_LINE = /^\s*--[a-z0-9-]+\s*:/;
const LITERAL = /\b(?:rgba?|hsla?)\(\s*[\d.]/g;

/** Raw colours in one desktop/ file: hex anywhere, or rgb()/hsl() with numbers. In the tokens file
 * a token's own definition line may hold its value and a hex comment. */
export function findDesktopColours(text, { tokens = false } = {}) {
  const hits = [];
  text.split(/\r?\n/).forEach((line, i) => {
    if (tokens && TOKEN_LINE.test(line)) return;
    for (const h of findHex(line)) hits.push({ line: i + 1, text: h });
    for (const m of line.matchAll(LITERAL)) hits.push({ line: i + 1, text: line.slice(m.index, m.index + 24) });
  });
  return hits;
}

/** The colour problems of any file in scope */
export function findColours(file, text) {
  if (DESKTOP_SCOPE.test(file)) return findDesktopColours(text, { tokens: file === DESKTOP_TOKENS });
  return findRawColours(text);
}

if (isMain(import.meta.url)) {
  const root = repoRoot();
  const failures = [];
  for (const file of trackedFiles(root).filter(inScope)) {
    for (const hit of findColours(file, readFileSync(path.join(root, file), 'utf8'))) {
      failures.push(`${file}:${hit.line}: ${hit.text}`);
    }
  }
  if (failures.length) {
    console.error('colors: FAILED (use the semantic token classes from tailwind.config.js; in desktop/, rgb(var(--token)))');
    for (const f of failures) console.error(`  ${f}`);
    process.exit(1);
  }
  console.log('colors: ok (no raw palette classes or hex colours outside tokens.css)');
}

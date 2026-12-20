// Checks for the new desktop app in desktop/ (plan Phase AE), which must contain no inherited code:
//   1. the earlier product's or its company's name appears nowhere in it, with no exceptions
//      (brand/allowed-mentions.txt does not apply there);
//   2. none of its code files reach into the old app's code (frontend/src or frontend/src-tauri/src);
//      Markdown may name those folders.
//      Reading the old app's schema files (frontend/src-tauri/migrations) to build test data is allowed.
// Usage: node scripts/lint/desktop.mjs
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { isMain, repoRoot, trackedFiles } from './lib.mjs';
import { findMentions } from './brand.mjs';
import { isProbablyText } from './dashes.mjs';

const OLD_CODE = /frontend\/src(?:\/|-tauri\/src\b)/;

/** Problems in one desktop/ file's text */
export function findDesktopProblems(text, { code = true } = {}) {
  const problems = findMentions(text).map((h) => ({ line: h.line, kind: 'earlier product name', text: h.text }));
  if (!code) return problems;
  text.split('\n').forEach((line, i) => {
    if (OLD_CODE.test(line)) problems.push({ line: i + 1, kind: 'reaches into the old app', text: line.trim().slice(0, 120) });
  });
  return problems;
}

if (isMain(import.meta.url)) {
  const root = repoRoot();
  let failures = 0;
  for (const file of trackedFiles(root).filter((f) => f.startsWith('desktop/'))) {
    const buf = readFileSync(path.join(root, file));
    if (!isProbablyText(file, buf)) continue;
    for (const p of findDesktopProblems(buf.toString('utf8'), { code: !file.endsWith('.md') })) {
      console.error(`${file}:${p.line}: ${p.kind}: ${p.text}`);
      failures += 1;
    }
  }
  if (failures) {
    console.error(`desktop: ${failures} problem(s) in desktop/`);
    process.exit(1);
  }
  console.log('desktop: no inherited names or code paths in desktop/');
}

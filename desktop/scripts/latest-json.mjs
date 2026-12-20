// Writes latest.json, the small file installed copies of Chatterleaf (the earlier app and this
// one) read from the latest release to learn of a newer version: the version, the notes, the date,
// and for each system the update file's address and its signature.
// Usage: node scripts/latest-json.mjs <version> <notes file> <mac update> <mac .sig> [<windows installer> <windows .sig>] > latest.json
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

/** Releases stay at the repository's first address, which GitHub forwards (CLAUDE.md) */
export const RELEASES = 'https://github.com/openedtools/Quire/releases/download';

/** The file's contents. A system with no update file is left out, so its copies see no update. */
export function latest({ version, notes, date, mac, windows }) {
  if (!/^\d+\.\d+\.\d+$/.test(version)) throw new Error(`not a version: ${version}`);
  const entry = (what, p) => {
    if (!p?.file || !p.signature?.trim()) throw new Error(`the ${what} update file or its signature is missing`);
    return { signature: p.signature.trim(), url: `${RELEASES}/v${version}/${encodeURIComponent(p.file)}` };
  };
  const platforms = { 'darwin-aarch64': entry('Mac', mac) };
  if (windows) platforms['windows-x86_64'] = entry('Windows', windows);
  return { version, notes: notes.trim(), pub_date: date, platforms };
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [version, notesFile, macFile, macSig, winFile, winSig] = process.argv.slice(2);
  const read = (f) => readFileSync(f, 'utf8');
  const out = latest({
    version,
    notes: read(notesFile),
    date: new Date().toISOString(),
    mac: { file: path.basename(macFile), signature: read(macSig) },
    windows: winFile ? { file: path.basename(winFile), signature: read(winSig) } : undefined,
  });
  process.stdout.write(`${JSON.stringify(out, null, 2)}\n`);
}

// Writes latest.json, the one small file an installed Chatterleaf fetches to learn whether a newer
// version exists (plan Phase U, UP3). The release attaches it, and the updater reads it from
// https://github.com/openedtools/Quire/releases/latest/download/latest.json.
// Usage: node scripts/make-latest-json.mjs <version> <notes-file> <mac-file> <mac-sig-file> <win-file> <win-sig-file> > latest.json
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const REPO = 'openedtools/Quire';

/** The updater's file: version, notes, date, and per platform the download address and signature. */
export function buildLatest({ version, notes, pubDate, mac, win }) {
  if (!/^\d+\.\d+\.\d+$/.test(version)) throw new Error(`Not a version number: ${version}`);
  for (const [name, p] of [['Mac', mac], ['Windows', win]]) {
    if (!p?.file || !p?.signature?.trim()) throw new Error(`${name} update file or signature is missing`);
  }
  const url = (file) => `https://github.com/${REPO}/releases/download/v${version}/${encodeURIComponent(file)}`;
  return {
    version,
    notes: notes.trim(),
    pub_date: pubDate,
    platforms: {
      'darwin-aarch64': { signature: mac.signature.trim(), url: url(mac.file) },
      'windows-x86_64': { signature: win.signature.trim(), url: url(win.file) },
    },
  };
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [version, notesFile, macFile, macSig, winFile, winSig] = process.argv.slice(2);
  const latest = buildLatest({
    version,
    notes: readFileSync(notesFile, 'utf8'),
    pubDate: new Date().toISOString(),
    mac: { file: path.basename(macFile), signature: readFileSync(macSig, 'utf8') },
    win: { file: path.basename(winFile), signature: readFileSync(winSig, 'utf8') },
  });
  process.stdout.write(`${JSON.stringify(latest, null, 2)}\n`);
}

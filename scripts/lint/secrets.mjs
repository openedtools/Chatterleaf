// Fails when a tracked file holds a private key: the updater's signing key (plan Phase U, UP2),
// as Tauri writes it (base64) or decoded, a signing key or password given to the build as a
// literal value, or a PEM private key. The updater key lives outside the repository:
//   ~/.config/quire/updater.key (made by scripts/updater-key.sh)
// Usage: node scripts/lint/secrets.mjs
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { isMain, repoRoot, trackedFiles } from './lib.mjs';
import { inScope } from './privacy.mjs';

/** Base64 of the whole 3-byte groups at the start of a text, so it matches inside a longer encoding. */
function base64Prefix(text) {
  const bytes = Buffer.from(text).subarray(0, Math.floor(Buffer.byteLength(text) / 3) * 3);
  return bytes.toString('base64');
}

const HEADERS = ['rsign encrypted', 'minisign encrypted', 'rsign', 'minisign'].map((kind) => `untrusted comment: ${kind} secret key`);

const RULES = [
  { kind: 'updater private key', re: /untrusted comment: (?:rsign|minisign) (?:encrypted )?secret key/i },
  { kind: 'updater private key', re: new RegExp(HEADERS.map(base64Prefix).join('|')) },
  // The key line itself: algorithm Ed, key derivation Sc, checksum B2
  { kind: 'updater private key', re: /\bRWRTY0Iy[A-Za-z0-9+/]{20,}/ },
  { kind: 'signing key value', re: /TAURI_SIGNING_PRIVATE_KEY(?:_PASSWORD)?\s*[=:]\s*["']?[A-Za-z0-9+/]/ },
  { kind: 'PEM private key', re: /-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY-----/ },
];

/** Returns [{ line, kind }] for each private key in one file's text. Never returns the key. */
export function findPrivateKeys(text) {
  const hits = [];
  text.split(/\r?\n/).forEach((line, i) => {
    for (const rule of RULES) if (rule.re.test(line)) hits.push({ line: i + 1, kind: rule.kind });
  });
  return hits;
}

if (isMain(import.meta.url)) {
  const root = repoRoot();
  const failures = [];
  for (const file of trackedFiles(root).filter(inScope)) {
    let text;
    try {
      text = readFileSync(path.join(root, file), 'utf8');
    } catch {
      continue;
    }
    for (const hit of findPrivateKeys(text)) failures.push(`${file}:${hit.line}: ${hit.kind}`);
  }
  if (failures.length) {
    console.error('secrets: FAILED (a private key must never be committed; remove it and make a new key)');
    for (const f of failures) console.error(`  ${f}`);
    process.exit(1);
  }
  console.log('secrets: ok (no private keys in tracked files)');
}

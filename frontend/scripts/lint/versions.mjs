// A release has one version number, written in four places: the app (tauri.conf.json), the npm
// package, the Rust crate and its Cargo.lock entry. They must agree, since the installer's name,
// the app's "About" and the GitHub release all come from them. The new desktop app (desktop/, plan
// AE) has the same four and must carry the same number until frontend/ is deleted, so its first
// release follows the earlier app's version on the same update channel.
// `node scripts/lint/versions.mjs` checks; `node scripts/lint/versions.mjs set 0.5.0` changes all
// eight at once.
import { readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { isMain } from './lib.mjs';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const FRONTEND = path.resolve(HERE, '..', '..');
const DESKTOP = path.resolve(FRONTEND, '..', 'desktop');
const FILES = {
  tauri: path.join(FRONTEND, 'src-tauri', 'tauri.conf.json'),
  npm: path.join(FRONTEND, 'package.json'),
  cargo: path.join(FRONTEND, 'src-tauri', 'Cargo.toml'),
  lock: path.join(FRONTEND, '..', 'Cargo.lock'),
  desktopTauri: path.join(DESKTOP, 'src-tauri', 'tauri.conf.json'),
  desktopNpm: path.join(DESKTOP, 'package.json'),
  desktopCargo: path.join(DESKTOP, 'src-tauri', 'Cargo.toml'),
  desktopLock: path.join(DESKTOP, 'src-tauri', 'Cargo.lock'),
};
const LABEL = {
  tauri: 'src-tauri/tauri.conf.json',
  npm: 'package.json',
  cargo: 'src-tauri/Cargo.toml',
  lock: 'Cargo.lock (the quire entry)',
  desktopTauri: 'desktop/src-tauri/tauri.conf.json',
  desktopNpm: 'desktop/package.json',
  desktopCargo: 'desktop/src-tauri/Cargo.toml',
  desktopLock: 'desktop/src-tauri/Cargo.lock (the chatterleaf entry)',
};

export const isVersion = (v) => typeof v === 'string' && /^\d+\.\d+\.\d+$/.test(v);

/** The four versions in, a list of problems out (empty when they agree). */
export function findVersionProblems(v) {
  const problems = [];
  if (!isVersion(v.tauri)) problems.push(`${LABEL.tauri}: "${v.tauri}" is not three numbers like 0.5.0`);
  for (const key of Object.keys(LABEL)) {
    if (key !== 'tauri' && v[key] !== v.tauri) problems.push(`${LABEL[key]} says ${v[key]} but ${LABEL.tauri} says ${v.tauri}`);
  }
  return problems;
}

const first = (text, re) => text.match(re)?.[1];
export function readVersions() {
  const text = Object.fromEntries(Object.entries(FILES).map(([k, f]) => [k, readFileSync(f, 'utf8')]));
  return {
    tauri: first(text.tauri, /"version":\s*"([^"]+)"/),
    npm: first(text.npm, /"version":\s*"([^"]+)"/),
    cargo: first(text.cargo, /^\[package\][^[]*?^version\s*=\s*"([^"]+)"/m),
    lock: first(text.lock, /\[\[package\]\]\nname = "quire"\nversion = "([^"]+)"/),
    desktopTauri: first(text.desktopTauri, /"version":\s*"([^"]+)"/),
    desktopNpm: first(text.desktopNpm, /"version":\s*"([^"]+)"/),
    desktopCargo: first(text.desktopCargo, /^\[package\][^[]*?^version\s*=\s*"([^"]+)"/m),
    desktopLock: first(text.desktopLock, /\[\[package\]\]\nname = "chatterleaf"\nversion = "([^"]+)"/),
  };
}

/** Each file's text with its own version replaced, and nothing else. */
export const setVersionText = {
  tauri: (t, v) => t.replace(/("version":\s*")[^"]+(")/, `$1${v}$2`),
  npm: (t, v) => t.replace(/("version":\s*")[^"]+(")/, `$1${v}$2`),
  cargo: (t, v) => t.replace(/(^\[package\][^[]*?^version\s*=\s*")[^"]+(")/m, `$1${v}$2`),
  lock: (t, v) => t.replace(/(\[\[package\]\]\nname = "quire"\nversion = ")[^"]+(")/, `$1${v}$2`),
  desktopTauri: (t, v) => t.replace(/("version":\s*")[^"]+(")/, `$1${v}$2`),
  desktopNpm: (t, v) => t.replace(/("version":\s*")[^"]+(")/, `$1${v}$2`),
  desktopCargo: (t, v) => t.replace(/(^\[package\][^[]*?^version\s*=\s*")[^"]+(")/m, `$1${v}$2`),
  desktopLock: (t, v) => t.replace(/(\[\[package\]\]\nname = "chatterleaf"\nversion = ")[^"]+(")/, `$1${v}$2`),
};

/** The one version both apps carry, after checking they agree; throws when they do not */
export function releaseVersion() {
  const versions = readVersions();
  const problems = findVersionProblems(versions);
  if (problems.length) throw new Error(problems.join('\n'));
  return versions.tauri;
}

if (isMain(import.meta.url)) {
  if (process.argv[2] === 'set') {
    const version = process.argv[3];
    if (!isVersion(version)) {
      console.error('Usage: node scripts/lint/versions.mjs set 0.5.0');
      process.exit(2);
    }
    for (const [key, file] of Object.entries(FILES)) writeFileSync(file, setVersionText[key](readFileSync(file, 'utf8'), version));
    console.log(`Version set to ${version} in ${Object.keys(FILES).length} files (both apps). Commit them, then run the release script.`);
  } else if (process.argv[2] === 'print') {
    // The checked version alone, for the release scripts
    try {
      console.log(releaseVersion());
    } catch (e) {
      console.error(`versions: ${e.message}`);
      process.exit(1);
    }
  } else {
    const versions = readVersions();
    const problems = findVersionProblems(versions);
    if (problems.length) {
      for (const p of problems) console.error(`versions: ${p}`);
      process.exit(1);
    }
    console.log(`versions: ok (${versions.tauri})`);
  }
}

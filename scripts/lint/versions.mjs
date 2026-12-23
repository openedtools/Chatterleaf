// A release has one version number, written in four places: the app (tauri.conf.json), its npm
// package, its Rust crate and the crate's Cargo.lock entry. They must agree, since the installer's
// name, the app's About page and the GitHub release all come from them.
// `node scripts/lint/versions.mjs` checks; `... set 0.15.0` changes all four at once; `... print`
// prints the checked number alone, for the release script.
import { readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { isMain } from './lib.mjs';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const JSON_VERSION = /("version":\s*")([^"]+)(")/;
/** Each file, and where its number is: what comes before, the number, what comes after */
export const PLACES = {
  'desktop/src-tauri/tauri.conf.json': JSON_VERSION,
  'desktop/package.json': JSON_VERSION,
  'desktop/src-tauri/Cargo.toml': /(^\[package\][^[]*?^version\s*=\s*")([^"]+)(")/m,
  'desktop/src-tauri/Cargo.lock': /(\[\[package\]\]\nname = "chatterleaf"\nversion = ")([^"]+)(")/,
};

export const isVersion = (v) => typeof v === 'string' && /^\d+\.\d+\.\d+$/.test(v);
export const versionIn = (file, text) => text.match(PLACES[file])?.[2];
/** The file's text with its own version replaced, and nothing else */
export const withVersion = (file, text, version) => text.replace(PLACES[file], (_, before, _old, after) => before + version + after);

/** File to version in, a list of problems out (empty when they agree) */
export function findVersionProblems(versions) {
  const [[app, expected], ...others] = Object.entries(versions);
  const problems = isVersion(expected) ? [] : [`${app}: "${expected}" is not three numbers like 0.15.0`];
  for (const [file, v] of others) if (v !== expected) problems.push(`${file} says ${v} but ${app} says ${expected}`);
  return problems;
}

const read = (file) => readFileSync(path.join(ROOT, file), 'utf8');
export const readVersions = () => Object.fromEntries(Object.keys(PLACES).map((file) => [file, versionIn(file, read(file))]));

if (isMain(import.meta.url)) {
  const [command, version] = process.argv.slice(2);
  if (command === 'set') {
    if (!isVersion(version)) {
      console.error('Usage: node scripts/lint/versions.mjs set 0.15.0');
      process.exit(2);
    }
    for (const file of Object.keys(PLACES)) writeFileSync(path.join(ROOT, file), withVersion(file, read(file), version));
    console.log(`Version set to ${version} in ${Object.keys(PLACES).length} files. Commit them, then run desktop/scripts/release.sh.`);
  } else {
    const versions = readVersions();
    const problems = findVersionProblems(versions);
    if (problems.length) {
      for (const p of problems) console.error(`versions: ${p}`);
      process.exit(1);
    }
    const [checked] = Object.values(versions);
    console.log(command === 'print' ? checked : `versions: ok (${checked})`);
  }
}

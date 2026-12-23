// Writes brand/brand.json's names into desktop/src-tauri/tauri.conf.json: productName, mainBinaryName
// (which stays "quire", because installed copies depend on it), identifier and window title.
// Usage: node scripts/brand-apply.mjs [--check]
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { isMain, repoRoot } from './lint/lib.mjs';

const EM = String.fromCharCode(0x2014);
const TEXT = new RegExp('^[^"\\\\\\u0000-\\u001f' + EM + ']{1,200}$');
const SLUG = /^[a-z0-9]+(-[a-z0-9]+)*$/;
const BUNDLE_ID = /^[a-z][a-z0-9]*(\.[a-z][a-z0-9-]*){2,}$/;
const DIR_NAME = new RegExp('^[^<>:"/\\\\|?*\\u0000-\\u001f' + EM + ']{1,80}$');

const FILES = {
  brand: 'brand/brand.json',
  conf: 'desktop/src-tauri/tauri.conf.json',
};

/** Returns a list of problems (empty when the brand is usable). */
export function validateBrand(b) {
  const problems = [];
  const text = (key, value, re = TEXT) => {
    if (typeof value !== 'string' || !re.test(value)) problems.push(`${key}: missing or contains a quote, backslash, control character or em dash`);
  };
  if (!b || typeof b !== 'object') return ['brand: not an object'];
  text('name', b.name);
  if (typeof b.slug !== 'string' || !SLUG.test(b.slug)) problems.push('slug: use lowercase letters, digits and single hyphens');
  if (typeof b.bundleId !== 'string' || !BUNDLE_ID.test(b.bundleId)) problems.push('bundleId: use a lowercase reverse domain name such as com.example.app');
  text('windowTitle', b.windowTitle);
  text('tagline', b.tagline);
  text('vaultDirName', b.vaultDirName, DIR_NAME);
  return problems;
}

function replaceFirst(text, re, build, what) {
  if (!re.test(text)) throw new Error(`tauri.conf.json: could not find ${what}`);
  return text.replace(re, (_m, head) => build(head));
}

/** Edits only the identity keys, so the rest of the file keeps its formatting. */
export function applyToTauriConf(input, b) {
  // Work on LF and restore CRLF at the end, so a Windows checkout keeps its line endings
  const crlf = input.includes('\r\n');
  const text = crlf ? input.replace(/\r\n/g, '\n') : input;
  let out = replaceFirst(text, /("productName"\s*:\s*)"[^"]*"/, (h) => `${h}${JSON.stringify(b.name)}`, 'productName');
  if (/"mainBinaryName"\s*:/.test(out)) {
    out = replaceFirst(out, /("mainBinaryName"\s*:\s*)"[^"]*"/, (h) => `${h}${JSON.stringify(b.slug)}`, 'mainBinaryName');
  } else {
    out = out.replace(/^([ \t]*)("productName"\s*:\s*"[^"]*",?)[ \t]*$/m, (_m, indent, line) => `${indent}${line}\n${indent}"mainBinaryName": ${JSON.stringify(b.slug)},`);
  }
  out = replaceFirst(out, /("identifier"\s*:\s*)"[^"]*"/, (h) => `${h}${JSON.stringify(b.bundleId)}`, 'identifier');
  out = replaceFirst(out, /("windows"\s*:\s*\[\s*\{[^{}]*?"title"\s*:\s*)"[^"]*"/s, (h) => `${h}${JSON.stringify(b.windowTitle)}`, 'the main window title');
  JSON.parse(out); // throws if an edit broke the file
  return crlf ? out.replace(/\n/g, '\r\n') : out;
}

function load(root) {
  const brand = JSON.parse(readFileSync(path.join(root, FILES.brand), 'utf8'));
  const problems = validateBrand(brand);
  if (problems.length) throw new Error('brand/brand.json is not valid:\n  ' + problems.join('\n  '));
  return brand;
}

function expected(root) {
  const brand = load(root);
  return [{ file: FILES.conf, content: applyToTauriConf(readFileSync(path.join(root, FILES.conf), 'utf8'), brand) }];
}

const lf = (s) => s.replace(/\r\n/g, '\n');

/** Files that differ from what brand.json says they should contain (line endings are ignored). */
export function checkAll(root) {
  return expected(root)
    .filter(({ file, content }) => !existsSync(path.join(root, file)) || lf(readFileSync(path.join(root, file), 'utf8')) !== lf(content))
    .map(({ file }) => file);
}

/** Writes every file that is missing or different. Returns the files written. */
export function applyAll(root) {
  const written = [];
  for (const { file, content } of expected(root)) {
    const full = path.join(root, file);
    if (existsSync(full) && lf(readFileSync(full, 'utf8')) === lf(content)) continue;
    mkdirSync(path.dirname(full), { recursive: true });
    writeFileSync(full, content);
    written.push(file);
  }
  return written;
}

function main() {
  const root = repoRoot();
  if (process.argv.includes('--check')) {
    const drift = checkAll(root);
    if (drift.length) {
      console.error('brand: FAILED, these files do not match brand/brand.json (run `node scripts/brand-apply.mjs`):');
      for (const f of drift) console.error('  ' + f);
      process.exit(1);
    }
    console.log('brand: ok (generated files match brand/brand.json)');
    return;
  }
  const written = applyAll(root);
  console.log(written.length ? `brand: updated ${written.join(', ')}` : 'brand: already up to date');
}

if (isMain(import.meta.url)) main();

import { afterAll, beforeAll, describe, expect, test } from 'bun:test';
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
// @ts-ignore plain ES module without types
import { applyAll, applyToTauriConf, checkAll, validateBrand } from '../scripts/brand-apply.mjs';

const REPO = path.resolve(import.meta.dir, '..');
const realBrand = JSON.parse(readFileSync(path.join(REPO, 'brand/brand.json'), 'utf8'));
const realConf = readFileSync(path.join(REPO, 'desktop/src-tauri/tauri.conf.json'), 'utf8');

const brand = (over: Record<string, unknown> = {}) => ({ ...realBrand, ...over });

describe('validateBrand', () => {
  test('accepts the repository brand file', () => {
    expect(validateBrand(realBrand)).toEqual([]);
  });

  test.each([
    ['name', ''],
    ['slug', 'Chatterleaf'],
    ['slug', 'has space'],
    ['bundleId', 'notes'],
    ['bundleId', 'com.Open.Tools'],
    ['windowTitle', 'say "hi"'],
    ['tagline', 'back\\slash'],
    ['tagline', 'with ' + String.fromCharCode(0x2014) + ' dash'],
  ])('rejects a bad %s (%p)', (key, value) => {
    const problems = validateBrand(brand({ [key]: value }));
    expect(problems.length).toBeGreaterThan(0);
    expect(problems.join(' ')).toContain(key);
  });
});

describe('applyToTauriConf', () => {
  const next = brand({ name: 'Marginalia', slug: 'marginalia', windowTitle: 'Marginalia', bundleId: 'com.openedtools.notes' });

  test('sets the four identity fields and leaves everything else as it was', () => {
    const out = applyToTauriConf(realConf, next);
    const before = JSON.parse(realConf);
    const after = JSON.parse(out);
    expect(after.productName).toBe('Marginalia');
    expect(after.mainBinaryName).toBe('marginalia');
    expect(after.identifier).toBe('com.openedtools.notes');
    expect(after.app.windows[0].title).toBe('Marginalia');
    // Everything else is untouched
    const strip = (c: any) => {
      const copy = JSON.parse(JSON.stringify(c));
      delete copy.productName; delete copy.mainBinaryName; delete copy.identifier; delete copy.app.windows[0].title;
      return copy;
    };
    expect(strip(after)).toEqual(strip(before));
  });

  test('is idempotent', () => {
    const once = applyToTauriConf(realConf, next);
    expect(applyToTauriConf(once, next)).toBe(once);
  });

  test('a CRLF file (a Windows checkout) is edited correctly and stays CRLF', () => {
    // Without a mainBinaryName line, so the insertion path is exercised on CRLF too
    const withoutBinaryName = realConf.split('\n').filter((l: string) => !l.includes('mainBinaryName')).join('\n');
    const crlf = withoutBinaryName.replace(/\n/g, '\r\n');
    const out = applyToTauriConf(crlf, next);
    expect(JSON.parse(out).mainBinaryName).toBe('marginalia');
    expect(out.includes('\r\n')).toBe(true);
    expect(out.replace(/\r\n/g, '').includes('\n')).toBe(false); // no bare LF left behind
    expect(applyToTauriConf(out, next)).toBe(out);
  });

  test('keeps the original formatting (a line-level diff of a few lines)', () => {
    const out = applyToTauriConf(realConf, next).split('\n');
    const orig = realConf.split('\n');
    // Count lines that are new, ignoring position (an inserted line shifts everything after it)
    const available = new Map<string, number>();
    for (const l of orig) available.set(l, (available.get(l) ?? 0) + 1);
    let added = 0;
    for (const l of out) {
      const n = available.get(l) ?? 0;
      if (n > 0) available.set(l, n - 1);
      else added += 1;
    }
    expect(Math.abs(out.length - orig.length)).toBeLessThanOrEqual(1);
    expect(added).toBeLessThanOrEqual(4); // productName, mainBinaryName, identifier, title
    expect(added).toBeGreaterThan(0);
  });
});

describe('apply and check against a repository tree', () => {
  let root: string;
  beforeAll(() => {
    root = mkdtempSync(path.join(tmpdir(), 'brand-'));
    mkdirSync(path.join(root, 'brand'), { recursive: true });
    mkdirSync(path.join(root, 'desktop/src-tauri'), { recursive: true });
    cpSync(path.join(REPO, 'brand/brand.json'), path.join(root, 'brand/brand.json'));
    cpSync(path.join(REPO, 'desktop/src-tauri/tauri.conf.json'), path.join(root, 'desktop/src-tauri/tauri.conf.json'));
  });
  afterAll(() => rmSync(root, { recursive: true, force: true }));

  test('no drift as committed, whatever the line endings; drift after a rename until applied', () => {
    expect(checkAll(root)).toEqual([]);
    const conf = path.join(root, 'desktop/src-tauri/tauri.conf.json');
    writeFileSync(conf, readFileSync(conf, 'utf8').replace(/\r?\n/g, '\r\n'));
    expect(checkAll(root)).toEqual([]);

    const file = path.join(root, 'brand/brand.json');
    writeFileSync(file, JSON.stringify({ ...realBrand, name: 'Marginalia' }, null, 2));
    const drift = checkAll(root);
    expect(drift.length).toBeGreaterThan(0);
    applyAll(root);
    expect(checkAll(root)).toEqual([]);
    writeFileSync(file, JSON.stringify(realBrand, null, 2));
    applyAll(root);
  });

  test("the program keeps its old file name, and its identity follows the brand", () => {
    const conf = path.join(root, 'desktop/src-tauri/tauri.conf.json');
    const desktop = JSON.parse(readFileSync(conf, 'utf8'));
    expect(desktop.mainBinaryName).toBe(realBrand.slug);
    expect(desktop.identifier).toBe(realBrand.bundleId);
    expect(desktop.productName).toBe(realBrand.name);
    writeFileSync(conf, readFileSync(conf, 'utf8').replace(/"mainBinaryName": "[^"]+"/, '"mainBinaryName": "chatterleaf"'));
    expect(checkAll(root)).toEqual(['desktop/src-tauri/tauri.conf.json']);
    applyAll(root);
    expect(JSON.parse(readFileSync(conf, 'utf8')).mainBinaryName).toBe(realBrand.slug);
  });
});

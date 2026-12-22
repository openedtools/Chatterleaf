import { describe, expect, test } from 'bun:test';
// @ts-ignore plain ES module without types
import { findVersionProblems, isVersion, readVersions, versionIn, withVersion } from '../../scripts/lint/versions.mjs';

const APP = 'desktop/src-tauri/tauri.conf.json';
const CARGO = 'desktop/src-tauri/Cargo.toml';
const LOCK = 'desktop/src-tauri/Cargo.lock';

describe('release versions', () => {
  test('a version is three plain numbers', () => {
    for (const v of ['0.5.0', '1.12.3']) expect(isVersion(v)).toBe(true);
    for (const v of ['0.5', 'v0.5.0', '0.5.0-beta', '0.5.0.1', '', undefined]) expect(isVersion(v)).toBe(false);
  });

  test('the four places agree now, and one that differs is named', () => {
    const now = readVersions();
    expect(Object.keys(now)).toHaveLength(4);
    expect(findVersionProblems(now)).toEqual([]);
    for (const file of Object.keys(now).slice(1)) expect(findVersionProblems({ ...now, [file]: '0.0.1' })).toEqual([`${file} says 0.0.1 but ${APP} says ${now[APP]}`]);
    expect(findVersionProblems({ [APP]: 'v0.5' })[0]).toContain('three numbers');
  });

  test("setting a version changes the app's own number and nothing else", () => {
    const conf = '{\n  "productName": "Chatterleaf",\n  "version": "0.4.1",\n  "x": "0.4.1"\n}';
    expect(withVersion(APP, conf, '0.5.0')).toBe(conf.replace('"version": "0.4.1"', '"version": "0.5.0"'));
    const cargo = '[package]\nname = "chatterleaf"\nversion = "0.4.1"\n\n[dependencies]\nfoo = { version = "0.4.1" }\n';
    expect(withVersion(CARGO, cargo, '0.5.0')).toBe(cargo.replace('version = "0.4.1"\n\n', 'version = "0.5.0"\n\n'));
    const lock = '[[package]]\nname = "other"\nversion = "0.4.1"\n\n[[package]]\nname = "chatterleaf"\nversion = "0.4.2"\n';
    expect(versionIn(LOCK, lock)).toBe('0.4.2');
    expect(withVersion(LOCK, lock, '0.5.0')).toBe(lock.replace('0.4.2', '0.5.0'));
  });
});

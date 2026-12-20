import { describe, expect, test } from 'bun:test';
// @ts-ignore plain ES module without types
import { findVersionProblems, isVersion, readVersions, releaseVersion, setVersionText } from '../../scripts/lint/versions.mjs';

const ok = { tauri: '0.5.0', npm: '0.5.0', cargo: '0.5.0', lock: '0.5.0', desktopTauri: '0.5.0', desktopNpm: '0.5.0', desktopCargo: '0.5.0', desktopLock: '0.5.0' };

describe('release versions', () => {
  test('a version is three plain numbers', () => {
    for (const v of ['0.5.0', '1.12.3']) expect(isVersion(v)).toBe(true);
    for (const v of ['0.5', 'v0.5.0', '0.5.0-beta', '0.5.0.1', '', undefined]) expect(isVersion(v)).toBe(false);
  });

  test('the app, the package, the Rust crate and its lock entry must agree', () => {
    expect(findVersionProblems(ok)).toEqual([]);
    expect(findVersionProblems({ ...ok, npm: '0.4.1' })[0]).toContain('package.json');
    expect(findVersionProblems({ ...ok, cargo: '0.4.1' })[0]).toContain('Cargo.toml');
    expect(findVersionProblems({ ...ok, lock: '0.4.1' })[0]).toContain('Cargo.lock');
    expect(findVersionProblems({ ...ok, tauri: 'v0.5' })[0]).toContain('three numbers');
  });

  test('the new desktop app carries the same version as the earlier app', () => {
    expect(findVersionProblems({ ...ok, desktopTauri: '0.1.0' })[0]).toContain('desktop/src-tauri/tauri.conf.json');
    expect(findVersionProblems({ ...ok, desktopNpm: '0.1.0' })[0]).toContain('desktop/package.json');
    expect(findVersionProblems({ ...ok, desktopCargo: '0.1.0' })[0]).toContain('desktop/src-tauri/Cargo.toml');
    expect(findVersionProblems({ ...ok, desktopLock: undefined })[0]).toContain('chatterleaf entry');
    const now = readVersions();
    expect(Object.keys(now)).toHaveLength(8);
    expect(releaseVersion()).toBe(now.tauri);
    expect(now.desktopTauri).toBe(now.tauri);
  });

  test("the desktop app's lock entry is found by its own name", () => {
    const lock = '[[package]]\nname = "quire"\nversion = "0.4.1"\n\n[[package]]\nname = "chatterleaf"\nversion = "0.4.1"\n';
    expect(setVersionText.desktopLock(lock, '0.5.0')).toBe('[[package]]\nname = "quire"\nversion = "0.4.1"\n\n[[package]]\nname = "chatterleaf"\nversion = "0.5.0"\n');
  });

  test('setting a version changes only the quire entries', () => {
    expect(setVersionText.tauri('{\n  "productName": "Chatterleaf",\n  "version": "0.4.1",\n  "x": "0.4.1"\n}', '0.5.0')).toBe('{\n  "productName": "Chatterleaf",\n  "version": "0.5.0",\n  "x": "0.4.1"\n}');
    expect(setVersionText.cargo('[package]\nname = "quire"\nversion = "0.4.1"\n\n[dependencies]\nfoo = { version = "0.4.1" }\n', '0.5.0')).toBe('[package]\nname = "quire"\nversion = "0.5.0"\n\n[dependencies]\nfoo = { version = "0.4.1" }\n');
    const lock = 'name = "other"\nversion = "0.4.1"\n\n[[package]]\nname = "quire"\nversion = "0.4.1"\ndependencies = []\n';
    expect(setVersionText.lock(lock, '0.5.0')).toBe('name = "other"\nversion = "0.4.1"\n\n[[package]]\nname = "quire"\nversion = "0.5.0"\ndependencies = []\n');
  });
});

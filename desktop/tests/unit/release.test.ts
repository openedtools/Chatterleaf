import { describe, expect, test } from 'bun:test';
import { spawnSync } from 'node:child_process';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
// @ts-ignore plain ES module without types
import { buildMark, bundleProblems, EXPECTED, windowsInstallerProblems } from '../../scripts/check-bundle.mjs';
// @ts-ignore plain ES module without types
import { latest, RELEASES } from '../../scripts/latest-json.mjs';

const DESKTOP = path.resolve(import.meta.dir, '../..');
const SCRIPT = path.join(DESKTOP, 'scripts/release.sh');

/** Runs the release script's dry run with programs that would build or publish replaced by
 * stand-ins that only write down that they were called */
function dryRun(args: string[] = [], env: Record<string, string> = {}, stubs: Record<string, string> = {}) {
  const dir = mkdtempSync(path.join(tmpdir(), 'release-'));
  const bin = path.join(dir, 'bin');
  const calls = path.join(dir, 'calls.txt');
  mkdirSync(bin);
  writeFileSync(calls, '');
  for (const name of ['gh', 'cargo', 'bun', 'hdiutil', 'brew', 'codesign', 'xcrun', 'shasum', 'curl']) {
    const p = path.join(bin, name);
    writeFileSync(p, `#!/bin/sh\necho "${name} $*" >> "${calls}"\nexit 1\n`);
    chmodSync(p, 0o755);
  }
  for (const [name, body] of Object.entries(stubs)) {
    const p = path.join(bin, name);
    writeFileSync(p, `#!/bin/sh\n${body}\n`);
    chmodSync(p, 0o755);
  }
  const home = path.join(dir, 'home');
  mkdirSync(home);
  const r = spawnSync('bash', [SCRIPT, ...args], {
    encoding: 'utf8',
    env: { ...process.env, PATH: `${bin}:${process.env.PATH}`, HOME: home, CHATTERLEAF_RELEASE_OUT: path.join(dir, 'out'), ...env },
  });
  return { ...r, calls: readFileSync(calls, 'utf8'), dir };
}

describe('the release script (desktop/scripts/release.sh)', () => {
  test('is a dry run unless told to publish: it builds, signs and publishes nothing', () => {
    const r = dryRun();
    expect(r.status).toBe(0);
    expect(r.stdout).toContain('Dry run: nothing is built or published');
    expect(r.calls).toBe('');
    expect(existsSync(path.join(r.dir, 'out'))).toBe(false);
    expect(r.stdout).toMatch(/Dry run done: \d+ thing\(s\) would stop a real release/);
  });

  test('says every step it would take: the shipped release build, the bundle check, the same release names', () => {
    const { stdout } = dryRun(['--dry-run']);
    const version = JSON.parse(readFileSync(path.join(DESKTOP, 'package.json'), 'utf8')).version;
    expect(stdout).toContain(`version ${version}, tag v${version}, title "Chatterleaf ${version}"`);
    expect(stdout).toContain('bun tauri build --config src-tauri/tauri.release.conf.json');
    expect(stdout).toContain('check-bundle.mjs');
    expect(stdout).toContain(`Chatterleaf-${version}-mac-arm64.dmg`);
    expect(stdout).toContain(`Chatterleaf-${version}-windows-x64-setup.exe`);
    expect(stdout).toContain(`Chatterleaf-${version}-mac-arm64.app.tar.gz.sig`);
    expect(stdout).toContain('Chatterleaf-mac-arm64.dmg');
    expect(stdout).toContain('gh release create');
    expect(stdout).toContain('--repo openedtools/Quire');
    expect(stdout).toContain('FFMPEG-NOTICE.txt');
    // The bundle is checked before any file is copied for the release
    expect(stdout.indexOf('check-bundle.mjs')).toBeLessThan(stdout.indexOf('The release files'));
  });

  test('without the signing key, the FFmpeg source or a Windows installer it says a real release would stop', () => {
    const { stdout } = dryRun([], { CHATTERLEAF_FFMPEG_SRC: '/nonexistent' });
    expect(stdout).toContain('would stop here: missing the update signing key');
    expect(stdout).toContain("would stop here: missing FFmpeg's source");
    // The FFmpeg program itself is fetched, and checked against its checksum, by its own script
    expect(stdout).toContain('desktop/scripts/get-ffmpeg.sh mac');
    expect(stdout).toContain('would stop here: no Windows installer');
  });

  test('a Windows installer whose program is not a shipped build of this version stops the release', () => {
    const version = JSON.parse(readFileSync(path.join(DESKTOP, 'package.json'), 'utf8')).version;
    const dir = mkdtempSync(path.join(tmpdir(), 'win-'));
    const installer = path.join(dir, 'Chatterleaf_setup.exe');
    writeFileSync(installer, 'not really an installer');
    writeFileSync(`${installer}.sig`, 'sig');
    // A stand-in 7-Zip that "extracts" a development build's program
    const unpack = (kind: string) => ({
      '7zz': `for a in "$@"; do case "$a" in -o*) out="\${a#-o}";; esac; done; mkdir -p "$out/sub"; printf 'MZ...chatterleaf-build;version=${version};${kind};...' > "$out/sub/quire.exe"`,
    });
    const dev = dryRun([], { CHATTERLEAF_WIN_INSTALLER: installer }, unpack('development'));
    expect(dev.stdout).toContain('would stop here: the Windows installer');
    expect(dev.stdout).toContain('not a shipped build');
    const shipped = dryRun([], { CHATTERLEAF_WIN_INSTALLER: installer }, unpack('shipped'));
    expect(shipped.stdout).not.toContain('would stop here: the Windows installer');
    expect(shipped.stdout).toContain('the Windows installer holds a shipped build');
  });

  test('refuses an unknown option', () => {
    expect(dryRun(['--yes']).status).toBe(2);
  });
});

describe('the bundle check (desktop/scripts/check-bundle.mjs)', () => {
  const good = { CFBundleExecutable: 'quire', CFBundleIdentifier: 'com.openedtools.notes', LSMinimumSystemVersion: '14.2', CFBundleShortVersionString: '0.15.0' };
  const app = (beside: string[]) => {
    const dir = mkdtempSync(path.join(tmpdir(), 'bundle-'));
    const macos = path.join(dir, 'Chatterleaf.app/Contents/MacOS');
    mkdirSync(macos, { recursive: true });
    for (const name of ['quire', ...beside]) writeFileSync(path.join(macos, name), '');
    return path.join(dir, 'Chatterleaf.app');
  };

  test('passes a shipped build with the earlier app identity and both programs beside it', () => {
    expect(EXPECTED.program).toBe('quire');
    expect(bundleProblems(app(['ffmpeg', 'chatterleaf-model']), '0.15.0', { info: good, ask: () => ({ version: '0.15.0', shipped: true }) })).toEqual([]);
  });

  test('refuses a development build, another name, an older system, a wrong version or a missing program', () => {
    const problems = bundleProblems(app(['chatterleaf-model']), '0.15.0', {
      info: { ...good, CFBundleExecutable: 'chatterleaf', CFBundleIdentifier: 'com.example', LSMinimumSystemVersion: '13.0', CFBundleShortVersionString: '0.14.9' },
      ask: () => ({ version: '0.14.9', shipped: false }),
    });
    const text = problems.join('\n');
    for (const want of ['not "quire"', 'identifier', 'minimum macOS', 'bundle says version', 'ffmpeg is not bundled', 'not a shipped build', 'program says version']) {
      expect(text).toContain(want);
    }
    expect(bundleProblems(app(['ffmpeg', 'chatterleaf-model']), '0.15.0', { info: good, ask: () => null })).toEqual(['the program did not say how it was built (--build-info)']);
  });
});

describe('the Windows installer check (check-bundle.mjs --windows)', () => {
  const program = (text: string) => () => Buffer.from(`MZ\0\0${text}\0\0`);

  test('passes an installer whose quire.exe is a shipped build of the version', () => {
    expect(buildMark('0.15.0', true)).toBe('chatterleaf-build;version=0.15.0;shipped;');
    expect(windowsInstallerProblems('setup.exe', '0.15.0', { extract: program(buildMark('0.15.0', true)) })).toEqual([]);
  });

  test('refuses a development build, another version, an unmarked program or none', () => {
    expect(windowsInstallerProblems('setup.exe', '0.15.0', { extract: program(buildMark('0.15.0', false)) }).join()).toContain('not a shipped build');
    expect(windowsInstallerProblems('setup.exe', '0.15.0', { extract: program(buildMark('0.14.9', true)) }).join()).toContain('not version 0.15.0');
    expect(windowsInstallerProblems('setup.exe', '0.15.0', { extract: program('an older program') }).join()).toContain('no build mark');
    expect(windowsInstallerProblems('setup.exe', '0.15.0', { extract: () => null }).join()).toContain('no quire.exe');
  });
});

describe('latest.json (desktop/scripts/latest-json.mjs)', () => {
  test('points both systems at the release on the earlier address, signed', () => {
    const out = latest({
      version: '0.15.0',
      notes: ' Notes \n',
      date: '2026-12-20T00:00:00Z',
      mac: { file: 'Chatterleaf-0.15.0-mac-arm64.app.tar.gz', signature: 'sig-mac\n' },
      windows: { file: 'Chatterleaf-0.15.0-windows-x64-setup.exe', signature: 'sig-win' },
    });
    expect(RELEASES).toBe('https://github.com/openedtools/Quire/releases/download');
    expect(out.notes).toBe('Notes');
    expect(out.platforms['darwin-aarch64']).toEqual({ signature: 'sig-mac', url: `${RELEASES}/v0.15.0/Chatterleaf-0.15.0-mac-arm64.app.tar.gz` });
    expect(out.platforms['windows-x86_64'].url).toBe(`${RELEASES}/v0.15.0/Chatterleaf-0.15.0-windows-x64-setup.exe`);
  });

  test('refuses a bad version or an unsigned file', () => {
    expect(() => latest({ version: 'v1', notes: '', date: '', mac: { file: 'a', signature: 's' } })).toThrow();
    expect(() => latest({ version: '0.15.0', notes: '', date: '', mac: { file: 'a', signature: ' ' } })).toThrow();
  });
});

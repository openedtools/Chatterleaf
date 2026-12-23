// Checks a built Mac app before it is published (plan AE6): it must be a shipped build of the
// expected version (asked of the program itself with --build-info), under the earlier app's
// program name and identifier, for macOS 14.2 and later, with FFmpeg and the summary helper
// bundled beside it. Prints what it found; exits 1 with every problem when anything is off.
//
// A Windows installer is checked the same way without running it: its quire.exe is unpacked with
// 7-Zip and must carry the build mark a shipped build of the version writes into its program
// (desktop/src-tauri/src/release.rs BUILD_MARK).
// Usage: node scripts/check-bundle.mjs <Chatterleaf.app> <version>
//        node scripts/check-bundle.mjs --windows <Chatterleaf-setup.exe> <version>
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

export const EXPECTED = {
  program: 'quire',
  identifier: 'com.openedtools.notes',
  minimumSystem: '14.2',
  beside: ['ffmpeg', 'chatterleaf-model'],
};

/** The app's Info.plist as an object (plutil ships with macOS) */
export function readInfo(app) {
  const plist = path.join(app, 'Contents', 'Info.plist');
  return JSON.parse(execFileSync('plutil', ['-convert', 'json', '-o', '-', plist], { encoding: 'utf8' }));
}

/** What the program says about how it was built, or null when it cannot be asked */
export function askBuild(program) {
  try {
    const out = execFileSync(program, ['--build-info'], { encoding: 'utf8', timeout: 20_000, stdio: ['ignore', 'pipe', 'ignore'] });
    return JSON.parse(out.trim().split('\n').pop() ?? '');
  } catch {
    return null;
  }
}

/** Every problem with the bundle at `app` for `version`; empty when it may be published */
export function bundleProblems(app, version, { info = readInfo(app), ask = askBuild } = {}) {
  const problems = [];
  const macos = path.join(app, 'Contents', 'MacOS');
  if (info.CFBundleExecutable !== EXPECTED.program) problems.push(`the program is "${info.CFBundleExecutable}", not "${EXPECTED.program}"`);
  if (info.CFBundleIdentifier !== EXPECTED.identifier) problems.push(`the identifier is "${info.CFBundleIdentifier}", not "${EXPECTED.identifier}"`);
  if (info.LSMinimumSystemVersion !== EXPECTED.minimumSystem) problems.push(`the minimum macOS is "${info.LSMinimumSystemVersion}", not ${EXPECTED.minimumSystem}`);
  if (info.CFBundleShortVersionString !== version) problems.push(`the bundle says version ${info.CFBundleShortVersionString}, not ${version}`);
  for (const name of EXPECTED.beside) {
    if (!existsSync(path.join(macos, name))) problems.push(`${name} is not bundled beside the app`);
  }
  const program = path.join(macos, EXPECTED.program);
  const built = existsSync(program) ? ask(program) : null;
  if (!built) problems.push('the program did not say how it was built (--build-info)');
  else {
    if (built.shipped !== true) problems.push('the program is not a shipped build: the release configuration did not turn the `shipped` feature on');
    if (built.version !== version) problems.push(`the program says version ${built.version}, not ${version}`);
    if (built.mark !== undefined && built.mark !== buildMark(version, true)) problems.push(`the program's build mark is "${built.mark}"`);
  }
  return problems;
}

/** The text a build writes into its program (release.rs BUILD_MARK) */
export function buildMark(version, shipped) {
  return `chatterleaf-build;version=${version};${shipped ? 'shipped' : 'development'};`;
}

/** The installer's quire.exe, unpacked with 7-Zip, or null when it has none */
export function extractWindowsProgram(installer) {
  const out = mkdtempSync(path.join(tmpdir(), 'chatterleaf-win-'));
  try {
    const run = spawnSync(process.env.CHATTERLEAF_7ZZ || '7zz', ['x', '-y', `-o${out}`, installer], { stdio: 'ignore' });
    if (run.error) throw new Error('7-Zip (7zz) is needed to look inside the Windows installer: brew install sevenzip');
    const find = (dir) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const full = path.join(dir, entry.name);
        if (entry.isDirectory()) {
          const found = find(full);
          if (found) return found;
        } else if (entry.name.toLowerCase() === `${EXPECTED.program}.exe`) return full;
      }
      return null;
    };
    const program = find(out);
    return program ? readFileSync(program) : null;
  } finally {
    rmSync(out, { recursive: true, force: true });
  }
}

/** Every problem with the Windows installer for `version`; empty when it may be published */
export function windowsInstallerProblems(installer, version, { extract = extractWindowsProgram } = {}) {
  let program;
  try {
    program = extract(installer);
  } catch (e) {
    return [String(e instanceof Error ? e.message : e)];
  }
  if (!program) return [`the installer holds no ${EXPECTED.program}.exe`];
  const text = program.toString('latin1');
  if (text.includes(buildMark(version, true))) return [];
  const found = /chatterleaf-build;version=([^;]+);(shipped|development);/.exec(text);
  if (!found) return [`${EXPECTED.program}.exe carries no build mark: it was not built from this app`];
  const problems = [];
  if (found[2] !== 'shipped') problems.push(`${EXPECTED.program}.exe is not a shipped build: build it on the PC with --config src-tauri/tauri.release.conf.json`);
  if (found[1] !== version) problems.push(`${EXPECTED.program}.exe is version ${found[1]}, not version ${version}`);
  return problems;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url) && process.argv[2] === '--windows') {
  const [installer, version] = process.argv.slice(3);
  if (!installer || !version) {
    console.error('Usage: node scripts/check-bundle.mjs --windows <Chatterleaf-setup.exe> <version>');
    process.exit(2);
  }
  const problems = windowsInstallerProblems(installer, version);
  if (problems.length) {
    for (const p of problems) console.error(`windows: ${p}`);
    process.exit(1);
  }
  console.log(`windows: ok (${EXPECTED.program}.exe ${version}, shipped)`);
} else if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [app, version] = process.argv.slice(2);
  if (!app || !version) {
    console.error('Usage: node scripts/check-bundle.mjs <Chatterleaf.app> <version>');
    process.exit(2);
  }
  const problems = bundleProblems(app, version);
  if (problems.length) {
    for (const p of problems) console.error(`bundle: ${p}`);
    process.exit(1);
  }
  console.log(`bundle: ok (${EXPECTED.program} ${version}, shipped, ${EXPECTED.identifier}, macOS ${EXPECTED.minimumSystem}+, ${EXPECTED.beside.join(' and ')} bundled)`);
}

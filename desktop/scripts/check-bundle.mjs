// Checks a built Mac app before it is published (plan AE6): it must be a shipped build of the
// expected version (asked of the program itself with --build-info), under the earlier app's
// program name and identifier, for macOS 14.2 and later, with FFmpeg and the summary helper
// bundled beside it. Prints what it found; exits 1 with every problem when anything is off.
// Usage: node scripts/check-bundle.mjs <Chatterleaf.app> <version>
import { execFileSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

export const EXPECTED = {
  program: 'quire',
  identifier: 'com.openedtools.notes',
  minimumSystem: '14.2',
  beside: ['ffmpeg', 'llama-helper'],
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
  }
  return problems;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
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

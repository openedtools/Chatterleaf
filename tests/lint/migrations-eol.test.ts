import { expect, test } from 'bun:test';
import { execSync } from 'node:child_process';
import path from 'node:path';

const ROOT = path.resolve(import.meta.dir, '..', '..');

// The app works out each system's line endings itself (desktop/src-tauri/src/upgrade.rs, plan PK2)
test('the repository stores every migration with LF', () => {
  // What git stores (`i/`), not the checkout, which may be CRLF on Windows
  const rows = execSync('git ls-files --eol desktop/src-tauri/migrations', { cwd: ROOT, encoding: 'utf8' }).trim().split('\n');
  expect(rows.length).toBeGreaterThan(10);
  for (const row of rows) expect(row.startsWith('i/lf')).toBe(true);
});

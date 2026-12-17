import { expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import path from 'node:path';

const read = (file: string) => readFileSync(path.join(import.meta.dir, '../../..', file), 'utf8');

// The MIT licence's one condition: its notice stays in every copy (spec F-ID-6). About shows both files.
test('the upstream MIT notice stays in the third-party notices', () => {
  const notices = read('THIRD_PARTY_NOTICES.md');
  expect(notices).toMatch(/Copyright \(c\) 2024 \S+/);
  expect(notices).toContain('The above copyright notice and this permission notice shall be included in all');
  expect(notices).toContain('THE SOFTWARE IS PROVIDED "AS IS"');
});

test('Chatterleaf is under the AGPL, in the licence file and in Cargo', () => {
  expect(read('LICENSE.md')).toContain('GNU AFFERO GENERAL PUBLIC LICENSE');
  expect(read('frontend/src-tauri/Cargo.toml')).toContain('license = "AGPL-3.0-only"');
});

import { expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import path from 'node:path';

const read = (file: string) => readFileSync(path.join(import.meta.dir, '../..', file), 'utf8');

test('Chatterleaf is under the AGPL, in the licence file and in Cargo', () => {
  expect(read('LICENSE.md')).toContain('GNU AFFERO GENERAL PUBLIC LICENSE');
  for (const crate of ['src-tauri', 'model-runner']) expect(read(`desktop/${crate}/Cargo.toml`)).toContain('license = "AGPL-3.0-only"');
});

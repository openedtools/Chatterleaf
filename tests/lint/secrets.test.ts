import { describe, expect, test } from 'bun:test';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
// @ts-ignore plain ES module without types
import { findPrivateKeys } from '../../scripts/lint/secrets.mjs';

// Plan Phase U, UP2: the update signing key's private half must never be committed.
// Samples are built from parts, so this file never trips the check it tests.
const COMMENT = 'untrusted comment: ';
const SECRET = 'rsign encrypted ' + 'secret key';
const MINI_SECRET = 'minisign encrypted ' + 'secret key';
const b64 = (s: string) => Buffer.from(s).toString('base64');
const kinds = (text: string) => findPrivateKeys(text).map((h: { kind: string }) => h.kind);

describe('findPrivateKeys', () => {
  test('a Tauri private key file, as Tauri writes it (base64) or decoded, is found', () => {
    expect(kinds(b64(`${COMMENT}${SECRET}\nRWRTY0Iy` + 'A'.repeat(40) + '\n'))).toEqual(['updater private key']);
    expect(kinds(`${COMMENT}${SECRET}\nRWRTY0Iy` + 'A'.repeat(40))).toEqual(['updater private key', 'updater private key']);
    expect(kinds(`${COMMENT}${MINI_SECRET}`)).toEqual(['updater private key']);
  });

  test('a private key given to the build as a value is found', () => {
    expect(kinds('TAURI_SIGNING_PRIVATE_' + 'KEY=dW50cnVz' + 'x'.repeat(30))).toEqual(['signing key value']);
    expect(kinds('export TAURI_SIGNING_PRIVATE_KEY_' + 'PASSWORD="hunter2"')).toEqual(['signing key value']);
  });

  test('reading the key from a file or a variable passes', () => {
    expect(kinds('export TAURI_SIGNING_PRIVATE_KEY="$(cat "$KEY_FILE")"')).toEqual([]);
    expect(kinds('TAURI_SIGNING_PRIVATE_KEY_PASSWORD="${QUIRE_KEY_PASSWORD:-}"')).toEqual([]);
    expect(kinds('TAURI_SIGNING_PRIVATE_KEY=')).toEqual([]);
    expect(kinds('the variable TAURI_SIGNING_PRIVATE_KEY holds the key')).toEqual([]);
  });

  test('the public key passes', () => {
    expect(kinds(b64(`${COMMENT}minisign public key: 1234ABCD\nRWQ` + 'B'.repeat(40) + '\n'))).toEqual([]);
  });

  test('PEM private keys are found too', () => {
    expect(kinds('-----BEGIN ' + 'PRIVATE KEY-----')).toEqual(['PEM private key']);
    expect(kinds('-----BEGIN OPENSSH ' + 'PRIVATE KEY-----')).toEqual(['PEM private key']);
  });

  test('the check fails a repository with a committed private key', () => {
    const dir = mkdtempSync(path.join(tmpdir(), 'secrets-'));
    const git = (...args: string[]) => spawnSync('git', args, { cwd: dir, encoding: 'utf8' });
    git('init', '-q');
    mkdirSync(path.join(dir, 'keys'));
    writeFileSync(path.join(dir, 'keys', 'updater.key'), b64(`${COMMENT}${SECRET}\nRWRTY0Iy` + 'A'.repeat(40)));
    git('add', '.');
    const script = path.join(__dirname, '..', '..', 'scripts', 'lint', 'secrets.mjs');
    const r = spawnSync('node', [script], { cwd: dir, encoding: 'utf8' });
    expect(r.status).toBe(1);
    expect(r.stderr).toContain('keys/updater.key:1: updater private key');
  });
});

describe('updater-key.sh', () => {
  const script = path.join(__dirname, '..', '..', 'scripts', 'updater-key.sh');

  test('refuses to replace a key that already exists', () => {
    const home = mkdtempSync(path.join(tmpdir(), 'home-'));
    mkdirSync(path.join(home, '.config', 'quire'), { recursive: true });
    writeFileSync(path.join(home, '.config', 'quire', 'updater.key'), 'existing');
    const r = spawnSync('bash', [script], { env: { ...process.env, HOME: home }, encoding: 'utf8' });
    expect(r.status).not.toBe(0);
    expect(r.stderr).toMatch(/already exists/);
  });

  test('keeps the key outside the repository', () => {
    const text = require('node:fs').readFileSync(script, 'utf8');
    expect(text).toContain('$HOME/.config/quire/updater.key');
  });
});

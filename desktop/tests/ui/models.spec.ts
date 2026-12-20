import { expect, test } from '@playwright/test';
import { mockCore } from './mock-core';

const SHOTS = process.env.SHOTS_DIR;

type Emit = { model: string; state: string; done: number; total: number; message?: string | null };
const emit = (page: import('@playwright/test').Page, e: Emit) =>
  page.evaluate((e) => (window as unknown as { __speech: { emit: (e: Emit) => void } }).__speech.emit(e), e);

for (const scheme of ['light', 'dark'] as const) {
  test(`lists the models by engine with sizes, languages and states (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await mockCore(page);
    await page.goto('/');
    await page.getByRole('navigation', { name: 'Library' }).getByRole('link', { name: 'Settings' }).click();
    await page.getByRole('navigation', { name: 'Settings sections' }).getByRole('button', { name: 'Transcription' }).click();
    await expect(page.getByRole('heading', { level: 2, name: 'Transcription' })).toBeVisible();

    const parakeet = page.getByRole('region', { name: 'Parakeet' });
    const v3 = parakeet.getByRole('listitem', { name: 'Parakeet v3' });
    await expect(v3).toContainText('Recommended. 671 MB, 25 European languages.');
    await expect(v3.getByRole('status')).toHaveText('In use');
    await expect(v3.getByRole('button', { name: 'Use' })).toHaveCount(0);
    await expect(parakeet.getByRole('listitem', { name: 'Parakeet v2' })).toContainText('The earlier version. 661 MB, English only.');

    const whisper = page.getByRole('region', { name: 'Whisper' });
    const small = whisper.getByRole('listitem', { name: 'Whisper small, compressed' });
    await expect(small).toContainText('190 MB, about 100 languages.');
    await expect(small.getByRole('status')).toHaveText('Paused at 25%');
    await expect(small.getByRole('button', { name: 'Resume' })).toBeVisible();
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae5-transcription-${scheme}.png`, fullPage: true });
  });
}

test('download with progress, cancel, finish, then use the model', async ({ page }) => {
  await mockCore(page);
  await page.goto('/settings/?section=transcription');
  const base = page.getByRole('listitem', { name: 'Whisper base, compressed' });
  await base.getByRole('button', { name: 'Download' }).click();
  await emit(page, { model: 'base-q5_1', state: 'downloading', done: 30_000_000, total: 59_707_625 });
  await expect(base.getByRole('status')).toHaveText('Downloading, 50%');
  await base.getByRole('button', { name: 'Cancel' }).click();
  await expect(base.getByRole('status')).toHaveText('Paused at 50%');

  await base.getByRole('button', { name: 'Resume' }).click();
  await emit(page, { model: 'base-q5_1', state: 'downloading', done: 50_000_000, total: 59_707_625 });
  await expect(base.getByRole('status')).toHaveText('Downloading, 83%');
  await emit(page, { model: 'base-q5_1', state: 'ready', done: 59_707_625, total: 59_707_625 });
  await expect(base.getByRole('status')).toHaveText('Downloaded');

  await base.getByRole('button', { name: 'Use' }).click();
  await expect(base.getByRole('status')).toHaveText('In use');
  await expect(page.getByRole('listitem', { name: 'Parakeet v3' }).getByRole('status')).toHaveText('Downloaded');
});

test('a failed download says why, and deleting asks first', async ({ page }) => {
  await mockCore(page);
  await page.goto('/settings/?section=transcription');
  const v2 = page.getByRole('listitem', { name: 'Parakeet v2' });
  await v2.getByRole('button', { name: 'Download' }).click();
  await emit(page, {
    model: 'parakeet-tdt-0.6b-v2-int8',
    state: 'failed',
    done: 0,
    total: 661_331_448,
    message: 'vocab.txt did not match its published checksum, so it was deleted. Try the download again.',
  });
  await expect(v2).toContainText('did not match its published checksum');
  await expect(v2.getByRole('button', { name: 'Download' })).toBeVisible();

  const small = page.getByRole('listitem', { name: 'Whisper small, compressed' });
  await small.getByRole('button', { name: 'Delete' }).click();
  await expect(small).toContainText('Delete 48 MB?');
  await small.getByRole('button', { name: 'Keep' }).click();
  await expect(small.getByRole('status')).toHaveText('Paused at 25%');
  await small.getByRole('button', { name: 'Delete' }).click();
  await small.getByRole('button', { name: 'Delete' }).click();
  await expect(small.getByRole('status')).toHaveText('Not downloaded');
});

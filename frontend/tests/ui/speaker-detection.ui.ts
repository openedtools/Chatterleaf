import { expect, test, type Page } from '@playwright/test';
import path from 'node:path';

// Better speaker detection (plan Phase Z), mocked Tauri core.
const MOCK = path.join(__dirname, 'mock-tauri.js');

type Win = { __mockArgs: [string, Record<string, unknown>][]; __SPEAKER_MODELS__?: object; __emit: (e: string, p: unknown) => void; __stopDetect?: (e: string) => void };

async function openDialog(page: Page, models?: object) {
  await page.addInitScript((m) => { (window as unknown as Win).__SPEAKER_MODELS__ = m; }, models);
  await page.addInitScript({ path: MOCK });
  await page.goto('/meeting-details?id=meeting-1');
  await page.waitForLoadState('networkidle');
  await page.waitForTimeout(800);
  await page.getByRole('button', { name: 'Speakers' }).click();
  await page.getByRole('button', { name: /Detect speakers/ }).click();
  return page.getByRole('dialog');
}

const named = (page: Page, cmd: string) =>
  page.evaluate((c) => (window as unknown as Win).__mockArgs.filter(([n]) => n === c).map(([, a]) => a), cmd);

test('better detection is offered, says its size, and the ordinary way still works without it', async ({ page }) => {
  const dialog = await openDialog(page, { turns_downloaded: false });
  await expect(dialog).toContainText('Better detection (optional, 101 MB, once)');
  await expect(dialog.getByRole('button', { name: 'Detect speakers' })).toBeEnabled();
  await dialog.getByRole('button', { name: 'Download better detection' }).click();
  expect(await named(page, 'speaker_model_download')).toEqual([{ turns: true }]);
});

test('nothing is offered once it is there', async ({ page }) => {
  const dialog = await openDialog(page);
  await expect(dialog.getByRole('button', { name: 'Detect speakers' })).toBeEnabled();
  await expect(dialog.getByText('Better detection')).toHaveCount(0);
});

test('listening shows how far it is, and Stop goes back to the choices without an error', async ({ page }) => {
  const dialog = await openDialog(page);
  await dialog.getByRole('button', { name: 'Detect speakers' }).click();
  await page.evaluate(() => (window as unknown as Win).__emit('speaker-detection-progress', { meeting_id: 'meeting-1', phase: 'listening', done: 40, total: 100 }));
  await expect(dialog).toContainText('Hearing who speaks when… 40%');
  await dialog.getByRole('button', { name: 'Stop' }).click();
  await expect(dialog.getByLabel('How many people spoke?')).toBeEnabled();
  await expect(dialog.getByText(/failed|Stopped/)).toHaveCount(0);
  expect((await named(page, 'api_stop_detecting_speakers')).length).toBe(1);
});

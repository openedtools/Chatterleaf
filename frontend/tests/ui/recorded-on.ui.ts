import { expect, test } from '@playwright/test';
import path from 'node:path';

// A meeting recorded on another device (spec F-SYNC-5, F-SYNC-6; AC-SYNC-3), mocked Tauri core.
const MOCK = path.join(__dirname, 'mock-tauri.js');

test('it says where it was recorded, and only reading, copying, moving and renaming are offered', async ({ page }, info) => {
  await page.addInitScript({ path: MOCK });
  await page.addInitScript(() => {
    const internals = (window as unknown as { __TAURI_INTERNALS__: { invoke: (c: string, a?: Record<string, unknown>) => Promise<unknown> } }).__TAURI_INTERNALS__;
    const base = internals.invoke.bind(internals);
    internals.invoke = async (cmd, args = {}) => {
      const result = await base(cmd, args);
      if (cmd === 'api_get_meetings') return (result as object[]).map((m, i) => (i === 0 ? { ...m, recorded_on: 'iPhone' } : m));
      return result;
    };
  });
  await page.goto('/');
  await page.waitForLoadState('networkidle');
  const first = await page.evaluate(async () => {
    const internals = (window as unknown as { __TAURI_INTERNALS__: { invoke: (c: string) => Promise<{ id: string }[]> } }).__TAURI_INTERNALS__;
    return (await internals.invoke('api_get_meetings'))[0].id;
  });
  await page.goto(`/meeting-details?id=${first}`);
  await expect(page.getByTestId('recorded-on')).toContainText('Recorded on your iPhone. Edit it there.');
  await expect(page.getByTitle('Copy Transcript')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Continue recording' })).toHaveCount(0);
  await expect(page.getByTestId('audio-status')).toHaveCount(0);
  for (const gone of ['Open Recording Folder', 'Check the transcript for likely mistakes', 'Save Changes']) {
    await expect(page.getByTitle(gone)).toHaveCount(0);
  }
  await expect(page.getByRole('button', { name: /^Edit the line at/ })).toHaveCount(0);
  await expect(page.locator('[contenteditable="true"]')).toHaveCount(0);
  await page.screenshot({ path: `tests/ui/screenshots/recorded-on-${info.project.name}.png` });
});

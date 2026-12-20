import { expect, test, type Page } from '@playwright/test';
import { mockCore } from './mock-core';
import { mockMore } from './mock-ae5b';

// Plan AE5b, Record more: a meeting's More menu records a new part into it.

const POND = 'meeting-pond-committee';
const recCalls = (page: Page) => page.evaluate(() => (window as unknown as { __rec: { calls: { cmd: string; args: Record<string, unknown> }[] } }).__rec.calls);

test('Record more starts a new part of the meeting and opens the recording', async ({ page }) => {
  await mockCore(page);
  await mockMore(page);
  await page.goto(`/meeting/?id=${POND}`);
  await page.getByRole('button', { name: 'More for this meeting' }).click();
  await page.getByRole('menuitem', { name: 'Record more' }).click();
  await expect.poll(async () => ((await recCalls(page)).find((c) => c.cmd === 'recording_start')?.args.options as { continues?: string } | undefined)?.continues).toBe(POND);
  await expect(page).toHaveURL(/\/record\/?$/);
});

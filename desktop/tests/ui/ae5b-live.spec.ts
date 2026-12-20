import { expect, test, type Page } from '@playwright/test';
import { mockCore } from './mock-core';
import { mockMore } from './mock-ae5b';

// Plan AE5b, the live transcript: words shown as they are spoken, and the divider beside it.

const emit = (page: Page, event: Record<string, unknown>) =>
  page.evaluate((e) => (window as unknown as { __rec: { emit: (e: unknown) => void } }).__rec.emit(e), event);

async function recording(page: Page) {
  await mockCore(page);
  await mockMore(page);
  await page.goto('/');
  await page.getByRole('button', { name: 'Record', exact: true }).click();
  await expect(page).toHaveURL(/\/record\/$/);
  await emit(page, { kind: 'model', state: 'ready', message: null });
  await page.getByRole('complementary', { name: 'Tell people you are recording' }).getByRole('button', { name: 'Got it' }).click();
}

test('words still being spoken show lighter, and their line takes their place', async ({ page }) => {
  await recording(page);
  const preview = page.locator('[data-live-preview]');
  await emit(page, { kind: 'preview', start: 3, text: 'The benches by the' });
  await expect(preview).toHaveText(/The benches by the/);
  await emit(page, { kind: 'preview', start: 3, text: 'The benches by the pond' });
  await expect(preview).toHaveText(/The benches by the pond$/);
  await emit(page, { kind: 'line', line: { id: 'line-1', text: 'The benches by the pond need paint.', start: 3, end: 6, side: null } });
  await expect(preview).toHaveCount(0);
  await expect(page.getByText('The benches by the pond need paint.')).toBeVisible();
});

test('the divider beside the live transcript moves with the keys and the pointer, and is kept', async ({ page }) => {
  await recording(page);
  const divider = page.getByRole('separator', { name: 'Width of the live transcript' });
  const transcript = page.getByRole('region', { name: 'Live transcript' });
  await expect(divider).toHaveAttribute('aria-valuenow', '58');
  const before = (await transcript.boundingBox())!.width;
  await divider.focus();
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('ArrowRight');
  await expect(divider).toHaveAttribute('aria-valuenow', '68');
  expect((await transcript.boundingBox())!.width).toBeGreaterThan(before);
  // Dragged most of the way left: it stops where the transcript still has room
  const box = (await divider.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + 40);
  await page.mouse.down();
  await page.mouse.move(box.x - 900, box.y + 40, { steps: 5 });
  await page.mouse.up();
  await expect(divider).toHaveAttribute('aria-valuenow', '30');
  // Kept on this computer for the next recording
  expect(await page.evaluate(() => localStorage.getItem('chatterleaf.recording.transcriptShare'))).toBe('30');
  // Double-click puts it back
  const now = (await divider.boundingBox())!;
  await divider.dblclick({ position: { x: now.width / 2, y: now.height - 20 } });
  await expect(divider).toHaveAttribute('aria-valuenow', '58');
});

const SHOTS = process.env.SHOTS_DIR;
for (const scheme of ['light', 'dark'] as const) {
  test(`the live transcript with a preview and the divider (${scheme})`, async ({ page }) => {
    test.skip(!SHOTS, 'pictures only');
    await page.emulateMedia({ colorScheme: scheme });
    await recording(page);
    await emit(page, { kind: 'line', line: { id: 'line-1', text: 'The benches by the pond need paint.', start: 3, end: 6, side: null } });
    await expect(page.getByText('The benches by the pond need paint.')).toBeVisible();
    await emit(page, { kind: 'preview', start: 7, text: 'And the gate by the' });
    await expect(page.locator('[data-live-preview]')).toBeVisible();
    await page.getByRole('separator', { name: 'Width of the live transcript' }).hover();
    await page.screenshot({ path: `${SHOTS}/new-desktop-ae5b-live-${scheme}.png` });
  });
}

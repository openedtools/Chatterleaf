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

import { expect, test, type Page } from '@playwright/test';
import { mockCore } from './mock-core';

// The sidebar's search (plan AE5): titles and transcripts, each meeting with the line where the
// words are; choosing one opens the meeting at that line; Escape clears; Command F comes here,
// and Command comma opens Settings.

const SHOTS = process.env.SHOTS_DIR;
const side = (page: Page) => page.getByRole('navigation', { name: 'Library' });

for (const scheme of ['light', 'dark'] as const) {
  test(`finds meetings by their words, with the line marked (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await mockCore(page);
    await page.goto('/');
    const field = side(page).getByRole('searchbox', { name: 'Search meetings' });
    await field.fill('BENCH');
    const results = side(page).getByRole('region', { name: 'Search results' });
    await expect(results.getByRole('heading')).toHaveText('Found in 2 meetings');
    const links = results.getByRole('link');
    // Newest first
    await expect(links.nth(0)).toContainText('Pond committee');
    await expect(links.nth(0)).toContainText('3 lines');
    await expect(links.nth(1)).toContainText('Lily pad survey');
    await expect(links.nth(1).locator('mark')).toHaveText('bench');
    // The meeting list gives way while searching
    await expect(side(page).getByRole('heading', { name: 'Recent meetings' })).toHaveCount(0);
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae5-search-${scheme}.png` });
  });
}

test('a title match, nothing found, Escape, and opening a meeting at its line', async ({ page }) => {
  await mockCore(page);
  await page.goto('/');
  const field = side(page).getByRole('searchbox', { name: 'Search meetings' });
  const results = side(page).getByRole('region', { name: 'Search results' });
  // One letter is not searched for yet
  await field.fill('h');
  await expect(results.getByRole('heading')).toHaveText('Keep typing');
  await page.waitForTimeout(400);
  expect(await page.evaluate(() => (window as unknown as { __search: { calls: string[] } }).__search.calls)).toEqual([]);
  await field.fill('heron');
  await expect(results.getByRole('link')).toHaveCount(1);
  await expect(results.getByRole('link').locator('.title mark')).toHaveText('Heron');

  await field.fill('zebra crossing');
  await expect(results.getByRole('heading')).toHaveText('Nothing found');
  await expect(results).toContainText('No title, transcript or note holds \u201czebra crossing\u201d.');

  await field.press('Escape');
  await expect(field).toHaveValue('');
  await expect(side(page).getByRole('heading', { name: 'Recent meetings' })).toBeVisible();

  await field.fill('marigolds');
  await results.getByRole('link', { name: /Planting plan/ }).click();
  await expect(page).toHaveURL(/meeting\/\?id=meeting-planting-plan&t=480/);
  await expect(page.getByRole('heading', { level: 1, name: 'Planting plan' })).toBeVisible();
});

test('Command F comes to the search; Command comma opens Settings', async ({ page }) => {
  await mockCore(page);
  await page.goto('/meeting/?id=meeting-heron');
  await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
  await page.keyboard.press('ControlOrMeta+f');
  await expect(side(page).getByRole('searchbox', { name: 'Search meetings' })).toBeFocused();
  await page.keyboard.press('ControlOrMeta+Comma');
  await expect(page).toHaveURL(/\/settings\//);
  // In Settings, Command F finds settings instead
  await page.keyboard.press('ControlOrMeta+f');
  await expect(page.getByRole('searchbox', { name: 'Search settings' })).toBeFocused();
});

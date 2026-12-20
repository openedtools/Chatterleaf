import { expect, test } from '@playwright/test';
import { mockCore } from './mock-core';

const SHOTS = process.env.SHOTS_DIR;

for (const scheme of ['light', 'dark'] as const) {
  test.describe(`${scheme}`, () => {
    test.use({ colorScheme: scheme });

    test('lists the meetings and opens one', async ({ page }) => {
      await mockCore(page);
      await page.goto('/');
      const sidebar = page.getByRole('navigation', { name: 'Library' });
      await expect(sidebar.getByText('Private meeting recorder')).toBeVisible();
      await expect(page.getByRole('heading', { name: 'Record & Transcribe' })).toBeVisible();
      // Newest first, the meeting waiting to be deleted left out
      const rows = sidebar.locator('.meeting-row .title');
      await expect(rows).toHaveText(['Pond committee', 'Planting plan', 'Show prep', 'Heron sighting follow-up', 'Lily pad survey']);
      await expect(sidebar.getByText('Nov 12 \u00b7 32 min')).toBeVisible();
      if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae1-home-${scheme}.png` });

      await sidebar.getByRole('link', { name: /Pond committee/ }).click();
      await expect(page.getByRole('heading', { level: 1, name: 'Pond committee' })).toBeVisible();
      await expect(sidebar.getByRole('link', { name: /Pond committee/ })).toHaveAttribute('aria-current', 'page');
      await expect(page.getByText('Thursday, November 12')).toBeVisible();
      const summary = page.getByRole('region', { name: 'Summary' });
      await expect(summary.getByRole('heading', { name: 'Decisions' })).toBeVisible();
      await expect(summary.getByText('Fix the water tap by the gate.')).toBeVisible();
      await expect(summary.getByRole('img', { name: 'To do' })).toHaveCount(3);
      await expect(page.getByRole('region', { name: 'My notes' }).getByText(/weather-resistant/)).toBeVisible();
      const lines = page.getByRole('region', { name: 'Transcript' }).locator('.line');
      await expect(lines).toHaveCount(11);
      await expect(lines.nth(1)).toContainText('2:14');
      await expect(lines.nth(1)).toContainText('Priya');
      await expect(page.getByRole('region', { name: 'Who spoke when' })).toBeVisible();
      if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae1-${scheme}.png` });
    });
  });
}

test('folders narrow the list', async ({ page }) => {
  await mockCore(page);
  await page.goto('/');
  const sidebar = page.getByRole('navigation', { name: 'Library' });
  await sidebar.getByRole('button', { name: /^Pond Watch/ }).click();
  await expect(sidebar.locator('.meeting-row .title')).toHaveText(['Lily pad survey']);
  await expect(sidebar.getByRole('heading', { name: 'Pond Watch' })).toBeVisible();
  await sidebar.getByRole('button', { name: /All meetings/ }).click();
  await expect(sidebar.locator('.meeting-row')).toHaveCount(5);
});

test('a meeting without summary, notes or folder says so quietly', async ({ page }) => {
  await mockCore(page);
  await page.goto('/meeting/?id=meeting-heron');
  await expect(page.getByRole('heading', { level: 1, name: 'Heron sighting follow-up' })).toBeVisible();
  await expect(page.getByText('No summary yet.')).toBeVisible();
  await expect(page.getByText('No notes.')).toBeVisible();
  // An unnamed speaker shows as its slot
  await expect(page.locator('.line .who')).toHaveText(['Speaker 1']);
});

test('the reading view folds the sidebar away, and back', async ({ page }) => {
  await mockCore(page);
  await page.goto('/meeting/?id=meeting-pond-committee');
  await page.getByRole('button', { name: 'Reading view' }).click();
  await expect(page.getByRole('navigation', { name: 'Library' })).toBeHidden();
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae1-reading.png` });
  await page.getByRole('button', { name: 'Three columns' }).click();
  await expect(page.getByRole('navigation', { name: 'Library' })).toBeVisible();
});

test('the timeline goes to that moment in the transcript', async ({ page }) => {
  await mockCore(page);
  await page.goto('/meeting/?id=meeting-pond-committee');
  const band = page.getByRole('button', { name: 'Go to a moment in the transcript' });
  const box = (await band.boundingBox())!;
  // Halfway through the 32 minutes is 16:00: the last line started by then is Priya's at 15:40
  await band.click({ position: { x: box.width * 0.5, y: box.height / 2 } });
  await expect(page.locator('.line[data-lit="true"]')).toContainText('15:40');
  await page.getByRole('button', { name: 'Hide', exact: true }).click();
  await expect(band).toBeHidden();
});

test('a library that cannot be opened says why', async ({ page }) => {
  await mockCore(page, { problem: 'This library was changed by a newer version of Chatterleaf.' });
  await page.goto('/');
  await expect(page.getByTestId('home').getByRole('alert')).toHaveText(/newer version/);
});

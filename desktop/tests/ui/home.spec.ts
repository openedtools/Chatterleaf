import { expect, test, type Page } from '@playwright/test';
import { mockCore } from './mock-core';
import { mockMore } from './mock-ae5b';
import { mockPeople, peopleCalls, type PeopleOptions } from './mock-people';
import { mockAe6 } from './mock-ae6';

// Home opens on the day's meetings, not on recording

const SHOTS = process.env.SHOTS_DIR;
const ready = async (page: Page, options: PeopleOptions = {}) => {
  await page.clock.setFixedTime(new Date('2026-12-01T10:00:00Z'));
  await mockCore(page);
  await mockMore(page);
  await mockPeople(page, options);
  await mockAe6(page);
  await page.goto('/');
};

for (const scheme of ['light', 'dark'] as const) {
  test(`Home shows what you promised and who you met, and recording is one choice (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await ready(page, { typed: true });
    const home = page.getByTestId('home');
    const mine = home.getByRole('list', { name: 'What you promised' });
    await expect(mine.getByRole('listitem').first()).toContainText('Send the budgetOverdue since Nov 13');
    await expect(home.getByRole('button', { name: 'New meeting', exact: true })).toBeInViewport();
    await expect(home.getByLabel('Microphone')).toHaveCount(0);
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/home-today-${scheme}.png` });

    // Ticked in the note, and still there to be taken back
    await mine.getByRole('checkbox', { name: 'Send the budget' }).click();
    await expect(mine.getByRole('checkbox', { name: 'Send the budget' })).toBeChecked();
    expect((await peopleCalls(page, 'note_tick'))[0]).toMatchObject({ done: true });

    // The choices stay as they were left
    await home.getByRole('button', { name: 'Recording choices' }).click();
    await expect(home.getByLabel('Microphone')).toBeVisible();
    await page.reload();
    await expect(home.getByLabel('Microphone')).toBeVisible();

    await home.getByRole('region', { name: 'Before you meet' }).getByRole('link', { name: 'Lou' }).click();
    await expect(page.getByRole('heading', { name: 'Before you meet Lou' })).toBeVisible();
  });
}

test('a new library shows no empty lists', async ({ page }) => {
  await ready(page, { empty: true });
  const home = page.getByTestId('home');
  await expect(home.getByRole('button', { name: 'New meeting', exact: true })).toBeVisible();
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/home-empty.png` });
  await expect(home.getByRole('region', { name: 'You promised' })).toHaveCount(0);
  await expect(home.getByRole('region', { name: 'Before you meet' })).toHaveCount(0);
});

test('Home fits the smallest window', async ({ page }) => {
  await page.setViewportSize({ width: 720, height: 480 });
  await ready(page, { typed: true });
  await expect(page.getByTestId('home').getByRole('list', { name: 'What you promised' })).toBeVisible();
  expect(await page.locator('main').evaluate((m) => m.scrollWidth <= m.clientWidth)).toBe(true);
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/home-small.png`, fullPage: true });
});

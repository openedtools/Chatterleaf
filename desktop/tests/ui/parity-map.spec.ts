import { expect, test, type Page } from '@playwright/test';
import { mockCore } from './mock-core';
import { mockMore } from './mock-ae5b';
import { mockPeople, peopleCalls, type PeopleOptions } from './mock-people';

// Parity, People: the map of who meets with whom, its filters and limits, used from the keyboard,
// and the same links as a table.

const SHOTS = process.env.SHOTS_DIR;
const ready = async (page: Page, options: PeopleOptions = {}, url = '/people/?view=map') => {
  await mockCore(page);
  await mockMore(page);
  await mockPeople(page, options);
  await page.goto(url);
};
const people = (page: Page) => page.getByRole('group', { name: 'People on the map' }).getByRole('link');
const lines = (page: Page) => page.getByRole('group', { name: 'Lines between people' }).getByRole('button');

for (const scheme of ['light', 'dark'] as const) {
  test(`the map draws people and what links them (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await ready(page);
    await expect(people(page)).toHaveCount(6);
    await expect(page.getByRole('link', { name: 'Alex Morgan, 3 meetings' })).toBeVisible();
    await expect(page.getByRole('button', { name: 'Alex Morgan and Lou: 3 meetings together' })).toBeVisible();
    await expect(page.getByRole('button', { name: 'Lou and Robin Vale: one mentioned the other in 1 meeting' })).toBeVisible();
    await expect(page.getByText('1 meeting has no named speakers.')).toBeVisible();
    await expect(page.getByText('Summaries also give tasks to The treasurer, who is not in People.')).toBeVisible();
    // Colour is never alone: the folders are named under the map
    await expect(page.locator('.map-key')).toContainText('Garden Club');
    // More meetings together, a thicker line
    const width = (name: string) => page.getByRole('button', { name }).locator('.map-stroke').evaluate((el) => parseFloat(getComputedStyle(el).strokeWidth));
    expect(await width('Alex Morgan and Lou: 3 meetings together')).toBeGreaterThan(await width('Lou and Priya: 1 meeting together'));
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/map-${scheme}.png`, fullPage: true });
  });
}

test('a line lists its meetings, newest first, and closes', async ({ page }) => {
  await ready(page);
  const line = page.getByRole('button', { name: 'Alex Morgan and Lou: 3 meetings together' });
  await line.press('Enter');
  await expect(line).toHaveAttribute('aria-pressed', 'true');
  const list = page.getByRole('region', { name: 'Alex Morgan and Lou: 3 meetings together' });
  await expect(list.getByRole('link')).toHaveText(['Pond committee', 'Planting plan', 'Show prep']);
  await expect(list.getByRole('link').first()).toHaveAttribute('href', '/meeting/?id=meeting-pond-committee');
  await list.getByRole('button', { name: 'Close' }).click();
  await expect(list).toHaveCount(0);
});

test('Tab reaches people before lines, lights their links, and Enter opens the person', async ({ page }) => {
  await ready(page);
  await expect(people(page)).toHaveCount(6);
  await people(page).first().focus();
  const names: string[] = [];
  for (let i = 0; i < 7; i += 1) {
    names.push((await page.evaluate(() => document.activeElement?.getAttribute('role'))) ?? '');
    await page.keyboard.press('Tab');
  }
  expect(names).toEqual(['link', 'link', 'link', 'link', 'link', 'link', 'button']);
  const jo = page.getByRole('link', { name: 'Jo Hartwell-Featherstone, 1 meeting' });
  await jo.focus();
  await expect(page.getByRole('link', { name: 'Robin Vale, 2 meetings' })).toHaveAttribute('data-lit', 'true');
  await expect(page.getByRole('link', { name: 'Lou, 3 meetings' })).toHaveAttribute('data-lit', 'false');
  const ring = await jo.locator('.map-ring').evaluate((el) => getComputedStyle(el).stroke);
  expect(ring).not.toBe('rgba(0, 0, 0, 0)');
  await page.getByRole('link', { name: 'Lou, 3 meetings' }).press('Enter');
  await expect(page.getByRole('group', { name: 'About Lou' })).toBeVisible();
  await expect(page.getByRole('list', { name: 'People', exact: true }).getByRole('button', { name: /^Lou/ })).toBeFocused();
});

test('filters choose the meetings: dates, folder, how often, mentions', async ({ page }) => {
  await ready(page);
  await expect(people(page)).toHaveCount(6);
  await page.getByLabel('From').fill('2026-10-29');
  await page.getByLabel('To', { exact: true }).fill('2026-10-29');
  await expect(people(page)).toHaveCount(2);
  expect((await peopleCalls(page, 'people_map')).at(-1)!.ask).toMatchObject({ from: '2026-10-29T00:00:00.000Z', to: '2026-10-30T00:00:00.000Z' });
  await page.getByLabel('To', { exact: true }).fill('2026-10-01');
  await expect(page.getByText('The first day is after the last, so no meeting fits.')).toBeVisible();
  await page.getByLabel('From').fill('');
  await page.getByLabel('To', { exact: true }).fill('');
  await page.getByRole('group', { name: 'Which meetings' }).getByLabel('Folder').selectOption({ label: 'Pond Watch' });
  await expect(people(page)).toHaveCount(2);
  await page.getByRole('group', { name: 'Which meetings' }).getByLabel('Folder').selectOption({ label: 'In no folder' });
  await expect(page.getByText('Nobody is named in these meetings yet.')).toBeVisible();
  await expect(page.locator('main [data-paper-scrap], .people [data-paper-scrap]').first()).toBeVisible();
  await page.getByRole('group', { name: 'Which meetings' }).getByLabel('Folder').selectOption({ label: 'All meetings' });
  await page.getByLabel('Show mentions').uncheck();
  await expect(page.getByRole('button', { name: /one mentioned the other/ })).toHaveCount(0);
  await page.getByLabel('Together at least').selectOption({ label: '3 times' });
  await expect(people(page)).toHaveCount(2);
  await expect(lines(page)).toHaveCount(1);
  await expect(page.getByText('4 people have no one they met 3 times or more, so they are not shown.')).toBeVisible();
});

test('Hide me is on when I am marked, and can be turned off', async ({ page }) => {
  await ready(page, { me: 'person-alex' });
  await expect(people(page)).toHaveCount(5);
  await expect(page.getByLabel('Hide me (Alex Morgan)')).toBeChecked();
  await page.getByLabel('Hide me (Alex Morgan)').uncheck();
  await expect(page.getByRole('link', { name: 'Alex Morgan, 3 meetings' })).toBeVisible();
});

test('at most forty people are drawn, and the rest are counted', async ({ page }) => {
  await ready(page, { crowd: 40 });
  await expect(people(page)).toHaveCount(40);
  await expect(page.getByText('These are the 40 people met most. 6 more people are left out.')).toBeVisible();
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/map-forty.png`, fullPage: true });
});

test('the table lists the same links', async ({ page }) => {
  await ready(page);
  await expect(people(page)).toHaveCount(6);
  await page.getByRole('navigation', { name: 'Ways to see people' }).getByRole('link', { name: 'Table' }).click();
  const table = page.getByRole('table', { name: 'Who meets with whom' });
  await expect(table.getByRole('rowheader').first()).toHaveText('Alex Morgan and Lou');
  const together = table.getByRole('button', { name: 'Alex Morgan and Lou: 3 meetings together' });
  await together.click();
  await expect(together).toHaveAttribute('aria-expanded', 'true');
  await expect(table.getByRole('list').getByRole('link')).toHaveText(['Pond committee', 'Planting plan', 'Show prep']);
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/table-light.png`, fullPage: true });
  await table.getByRole('link', { name: 'Robin Vale' }).first().click();
  await expect(page.getByRole('group', { name: 'About Robin Vale' })).toBeVisible();
});

test('the map fits a small window', async ({ page }) => {
  await page.setViewportSize({ width: 720, height: 480 });
  await ready(page);
  await expect(people(page)).toHaveCount(6);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
  const paper = (await page.locator('.map-paper').boundingBox())!;
  for (const p of await people(page).all()) {
    const b = (await p.boundingBox())!;
    expect(b.x).toBeGreaterThanOrEqual(paper.x - 1);
    expect(b.x + b.width).toBeLessThanOrEqual(paper.x + paper.width + 1);
  }
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/map-small.png` });
});

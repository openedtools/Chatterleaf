import { expect, test, type Page } from '@playwright/test';
import path from 'node:path';

// The drawn look and the People list (plan Phase Y), against mock-tauri.js's made-up meetings.
const OUT = path.join(__dirname, 'screenshots');

async function open(page: Page, url: string) {
  await page.addInitScript({ path: path.join(__dirname, 'mock-tauri.js') });
  await page.goto(url);
  await page.waitForLoadState('networkidle');
  await page.waitForTimeout(600);
}
const shot = (page: Page, name: string) => page.screenshot({ path: path.join(OUT, `${name}-${test.info().project.name}.png`) });

test('every meeting has its own leaf, in its folder\'s colour (PY1, PY2)', async ({ page }) => {
  await open(page, '/');
  await page.getByRole('button', { name: 'Show meeting list' }).click();
  const sidebar = page.getByRole('complementary', { name: 'Meetings sidebar' });
  await sidebar.locator('[aria-expanded]').filter({ hasText: /^Planning/ }).first().click();
  await expect(sidebar.locator('[data-leaf="--speaker-3-ink"]')).toHaveCount(2);
  await expect(sidebar.locator('[data-leaf="--mark"]')).not.toHaveCount(0);
  const veins = await page.locator('[data-leaf] mask path').evaluateAll((all) => all.map((p) => p.getAttribute('d')));
  expect(new Set(veins).size).toBeGreaterThan(1);
  // Decoration only: a screen reader hears the names and nothing about the leaves
  await expect(page.locator('[data-leaf]:not([aria-hidden="true"])')).toHaveCount(0);
  await shot(page, '60-drawn-home');
});

test('the hills on Home never cover anything you can click (PY3)', async ({ page }) => {
  for (const [width, height] of [[1280, 800], [900, 620]]) {
    await page.setViewportSize({ width, height });
    await open(page, '/');
    await expect(page.locator('[data-home-hills]')).toBeVisible();
    await page.getByRole('button', { name: 'New meeting' }).last().click({ trial: true });
    const hills = (await page.locator('[data-home-hills]').boundingBox())!;
    const title = (await page.getByRole('heading', { name: /Welcome to/ }).boundingBox())!;
    expect(title.y).toBeGreaterThanOrEqual(hills.y + hills.height - 12);
    // Nothing is painted over the sky either
    const top = await page.evaluate(() => {
      const hills = document.querySelector('[data-home-hills]') as HTMLElement;
      const box = hills.getBoundingClientRect();
      hills.style.pointerEvents = 'auto';
      const over = document.elementsFromPoint(box.x + box.width / 2, 8);
      hills.style.pointerEvents = '';
      const above = over.slice(0, over.findIndex((e) => hills.contains(e)));
      return above.filter((e) => getComputedStyle(e).backgroundColor !== 'rgba(0, 0, 0, 0)').length;
    });
    expect(top).toBe(0);
    await shot(page, `61-home-${width}`);
  }
});

test('nothing sways for anyone who asks for less motion (PY3)', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await open(page, '/');
  const names = await page.locator('[data-sprig]').evaluateAll((all) => all.map((s) => getComputedStyle(s).animationName));
  expect(names.length).toBeGreaterThan(0);
  expect(new Set(names)).toEqual(new Set(['none']));
});

test('people sort, and group by the folder you mostly meet them in (PY6)', async ({ page }) => {
  await open(page, '/people');
  const listed = () => page.getByRole('button', { name: /meetings? · last/ }).locator('span.font-medium').allTextContents();
  expect(await listed()).toEqual(['Alex Morgan', 'Jordan Patel', 'Sam Lee']);
  await page.getByLabel('Sort by').selectOption('Most meetings');
  expect(await listed()).toEqual(['Alex Morgan', 'Sam Lee', 'Jordan Patel']);
  await page.getByRole('button', { name: 'By folder' }).click();
  await expect(page.getByRole('region', { name: 'Planning' }).getByRole('button')).toHaveCount(2);
  await expect(page.getByRole('region', { name: 'People' }).getByRole('button')).toHaveCount(1);
  await shot(page, '62-people-by-folder');
  // Kept for next time
  await page.reload();
  await expect(page.getByLabel('Sort by')).toHaveValue('most');
  await expect(page.getByRole('button', { name: 'By folder' })).toHaveAttribute('aria-pressed', 'true');
});

test('reaching a person on the map lights their lines and fades everyone they have not met (PY7)', async ({ page }) => {
  await open(page, '/people?view=map');
  const riley = page.getByRole('button', { name: /Riley Chen, mentioned only/ });
  const jordan = page.getByRole('button', { name: /Jordan Patel, 1 meeting/ });
  await expect(riley).toHaveAttribute('opacity', '1');
  await jordan.focus();
  await expect(riley).toHaveAttribute('opacity', '0.35');
  await expect(page.getByRole('button', { name: /Alex Morgan, 3 meetings/ })).toHaveAttribute('opacity', '1');
  await shot(page, '63-map-person');
  await jordan.blur();
  await expect(riley).toHaveAttribute('opacity', '1');
  await expect(page.getByRole('list', { name: 'Folder colours' })).toContainText('Planning');
});

test('a large library draws the 40 people met most and says who is left (PY7)', async ({ page }) => {
  await open(page, '/people?view=map&crowd=45');
  await expect(page.getByTestId('map-left')).toContainText('5 people more are in the table');
  await expect(page.getByRole('button', { name: /^Person \d+, \d+ meetings/ })).toHaveCount(40);
  await expect(page.getByRole('button', { name: /^Person 45,/ })).toHaveCount(0);
  await page.getByRole('button', { name: 'Table' }).click();
  await expect(page.getByTestId('people-map-table').locator('tbody tr')).toHaveCount(44);
});

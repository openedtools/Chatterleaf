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

test('the paper scene on Home leaves the title and links clear (PAD7)', async ({ page }) => {
  for (const [width, height] of [[1280, 800], [900, 620]]) {
    await page.setViewportSize({ width, height });
    await open(page, '/');
    const band = page.locator('[data-paper-band]');
    await expect(band).toBeVisible();
    const scene = (await band.boundingBox())!;
    const title = (await page.getByRole('heading', { name: 'Record & Transcribe' }).boundingBox())!;
    expect(title.y + title.height).toBeLessThanOrEqual(scene.y + 4);
    // The leaf is the record button, in the middle of the scene
    const leaf = page.getByRole('main').getByRole('button', { name: 'Start recording' });
    await leaf.click({ trial: true });
    const box = (await leaf.boundingBox())!;
    expect(Math.abs(box.x + box.width / 2 - (scene.x + scene.width / 2))).toBeLessThan(4);
    for (const name of ['New meeting', 'Record my thoughts']) {
      const link = (await page.getByRole('main').getByRole('button', { name }).last().boundingBox())!;
      expect(link.y).toBeGreaterThan(scene.y + scene.height);
    }
    await expect(page.getByRole('main').getByRole('link', { name: 'Recording options' })).toHaveAttribute('href', /settings\?tab=recording/);
    await shot(page, `61-home-${width}`);
  }
});

test('a recording that will not start from the leaf says why (PAD7)', async ({ page }) => {
  await page.addInitScript(() => { (window as unknown as { __mockStartFails: string }).__mockStartFails = 'microphone is busy'; });
  await open(page, '/');
  await page.getByRole('main').getByRole('button', { name: 'Start recording' }).click();
  await expect(page.getByText(/Microphone Not Available/)).toBeVisible();
});

test('at rest, the keyboard reaches only what Home shows (PAD7)', async ({ page }) => {
  await open(page, '/');
  await expect(page.getByRole('main').getByRole('heading', { level: 1 })).toHaveCount(1);
  await expect(page.getByRole('main').getByRole('button', { name: 'New meeting' })).toHaveCount(1);
  const inert = await page.evaluate(() => (document.querySelector('[aria-label="Live transcript"]') as HTMLElement & { inert: boolean }).inert);
  expect(inert).toBe(true);
});

test('with less motion, Home starts settled and nothing sways (PAD7)', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await open(page, '/');
  const offsets = await page.locator('[data-paper-band] > svg > path').evaluateAll((all) => all.map((p) => p.getAttribute('transform')));
  expect(offsets.length).toBeGreaterThan(0);
  expect(new Set(offsets)).toEqual(new Set(['translate(0 0.0)']));
  await expect(page.locator('[data-sprig]')).toHaveCount(0);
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

import { expect, test, type Page } from '@playwright/test';
import { mockCore } from './mock-core';
import { mockMore, moreCalls } from './mock-ae5b';

// Plan AE5b, the welcome on first run: shown once from Home, each step remembered, then
// Home. The leaf begins it, and its wave shows how much of the speech model is here.

const SHOTS = process.env.SHOTS_DIR;
const MODEL = 'parakeet-tdt-0.6b-v3-int8';
const SIZE = 670619706;

const download = (page: Page, state: string, share: number, message: string | null = null) =>
  page.evaluate((e) => (window as unknown as { __speech: { emit: (e: unknown) => void } }).__speech.emit(e), { model: MODEL, state, done: Math.round(SIZE * share), total: SIZE, message });
const drawn = (page: Page) => page.locator('path[data-vein]').evaluate((p) => 1 - Number.parseFloat(getComputedStyle(p).strokeDashoffset));
const shot = async (page: Page, name: string) => {
  if (!SHOTS) return;
  await page.waitForTimeout(900);
  await page.screenshot({ path: `${SHOTS}/${name}.png` });
};

for (const scheme of ['light', 'dark'] as const) {
  test(`a first run is welcomed, step by step, then goes Home (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await mockCore(page, { recorder: { noModel: true } });
    await mockMore(page, { firstRun: true });
    await page.goto('/');
    await expect(page).toHaveURL(/\/welcome\/$/);
    await expect(page.getByRole('heading', { name: 'Welcome to Chatterleaf' })).toBeVisible();
    // The welcome has the window to itself
    await expect(page.locator('.sidebar')).toHaveCount(0);
    await shot(page, `welcome-1-${scheme}`);

    await page.getByRole('button', { name: 'Begin' }).click();
    await expect(page.getByRole('heading', { name: 'One download, then it works offline' })).toBeFocused();
    await expect(page.locator('path[data-vein]')).toBeHidden();
    await shot(page, `welcome-2-${scheme}`);
    await page.getByRole('button', { name: 'Download', exact: true }).click();
    await download(page, 'downloading', 0.6);
    await expect(page.getByText('Downloading, 60%')).toBeVisible();
    expect(await drawn(page)).toBeCloseTo(0.6, 2);
    await shot(page, `welcome-2-downloading-${scheme}`);

    await page.getByRole('button', { name: 'Carry on while it downloads' }).click();
    await expect(page.getByRole('heading', { name: 'What it listens to' })).toBeFocused();
    await expect(page.getByRole('region', { name: 'Microphone' })).toBeVisible();
    await expect(page.getByText('The speech model is still downloading, 60%.')).toBeVisible();
    await shot(page, `welcome-3-${scheme}`);
    await download(page, 'ready', 1);
    await expect(page.getByText(/still downloading/)).toHaveCount(0);
    await expect.poll(() => drawn(page)).toBe(1);

    await page.getByRole('button', { name: 'Start using Chatterleaf' }).click();
    await expect(page.getByRole('heading', { name: 'Record & Transcribe' })).toBeVisible();
    await expect(page.getByRole('button', { name: 'Record', exact: true })).toBeVisible();
    await expect.poll(async () => (await page.locator('.sidebar').boundingBox())?.width).toBe(236);
    await shot(page, `welcome-4-home-${scheme}`);
    const sets = (await moreCalls(page)).filter((c) => c.cmd === 'onboarding_set').map((c) => c.args);
    expect(sets).toEqual([
      { step: 2, completed: false },
      { step: 3, completed: false },
      { step: 4, completed: true },
    ]);
  });
}

test('Home stops saying the speech model is missing once it has arrived', async ({ page }) => {
  await mockCore(page, { recorder: { noModel: true, modelProblem: 'Parakeet v3 is not downloaded yet.' } });
  await mockMore(page);
  await page.goto('/');
  await expect(page.getByText('Parakeet v3 is not downloaded yet.')).toBeVisible();
  await download(page, 'ready', 1);
  await expect(page.getByText('Parakeet v3 is not downloaded yet.')).toHaveCount(0);
});

test('a failed download says why, and can be tried again or left for later', async ({ page }) => {
  await mockCore(page, { recorder: { noModel: true } });
  await mockMore(page, { firstRun: true });
  await page.goto('/welcome/');
  await page.getByRole('button', { name: 'Begin' }).click();
  await page.getByRole('button', { name: 'Download', exact: true }).click();
  await download(page, 'failed', 0.3, 'The connection was lost.');
  await expect(page.getByText('The connection was lost.')).toBeVisible();
  await expect(page.getByText('Paused at 30%')).toBeVisible();
  await page.getByRole('button', { name: 'Try again' }).click();
  await download(page, 'downloading', 0.4);
  await expect(page.getByText('The connection was lost.')).toHaveCount(0);
  await page.getByRole('button', { name: 'Cancel' }).click();
  await expect(page.getByRole('button', { name: 'Resume' })).toBeVisible();
  await page.getByRole('button', { name: 'Later' }).click();
  await expect(page.getByRole('heading', { name: 'What it listens to' })).toBeVisible();
});

test('a model already here is said to be ready, and the others are a click away', async ({ page }) => {
  await mockCore(page);
  await mockMore(page, { firstRun: true });
  await page.goto('/welcome/');
  await page.getByRole('button', { name: 'Begin' }).click();
  await expect(page.getByText('The speech model is ready.')).toBeVisible();
  await page.getByRole('button', { name: 'Other languages and models' }).click();
  await expect(page.getByRole('region', { name: 'Whisper' })).toBeVisible();
  await page.getByRole('button', { name: 'Back' }).click();
  await expect(page.getByRole('heading', { name: 'Welcome to Chatterleaf' })).toBeFocused();
});

test('every step fits the smallest window without sideways scrolling', async ({ page }) => {
  await page.setViewportSize({ width: 720, height: 480 });
  await mockCore(page, { recorder: { noModel: true } });
  await mockMore(page, { firstRun: true });
  await page.goto('/welcome/');
  const fits = () => page.locator('main').evaluate((m) => m.scrollWidth <= m.clientWidth);
  await expect(page.getByText('Tap the leaf to begin')).toBeInViewport();
  expect(await fits()).toBe(true);
  await shot(page, 'welcome-1-small');
  await page.getByRole('button', { name: 'Begin' }).click();
  await expect(page.getByRole('button', { name: 'Download', exact: true })).toBeInViewport();
  expect(await fits()).toBe(true);
  await page.getByRole('button', { name: 'Later' }).click();
  await page.getByRole('button', { name: 'Start using Chatterleaf' }).scrollIntoViewIfNeeded();
  expect(await fits()).toBe(true);
  await shot(page, 'welcome-3-small');
});

test('someone who set up the earlier app goes straight to Home', async ({ page }) => {
  await mockCore(page);
  await mockMore(page);
  await page.goto('/');
  await expect(page.getByRole('heading', { name: 'Record & Transcribe' })).toBeVisible();
  await page.waitForTimeout(300);
  await expect(page).not.toHaveURL(/welcome/);
});

test('the welcome can be skipped', async ({ page }) => {
  await mockCore(page);
  await mockMore(page, { firstRun: true });
  await page.goto('/');
  await page.getByRole('button', { name: 'Skip the welcome' }).click();
  await expect(page.getByRole('heading', { name: 'Record & Transcribe' })).toBeVisible();
  expect((await moreCalls(page)).filter((c) => c.cmd === 'onboarding_set').pop()?.args).toEqual({ step: 4, completed: true });
});

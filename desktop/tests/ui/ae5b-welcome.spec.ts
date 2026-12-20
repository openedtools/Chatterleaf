import { expect, test } from '@playwright/test';
import { mockCore } from './mock-core';
import { mockMore, moreCalls } from './mock-ae5b';

// Plan AE5b, the welcome on first run: shown once from Home, each step remembered, then Home.

const SHOTS = process.env.SHOTS_DIR;

for (const scheme of ['light', 'dark'] as const) {
  test(`a first run is welcomed, step by step, then goes Home (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await mockCore(page);
    await mockMore(page, { firstRun: true });
    await page.goto('/');
    await expect(page).toHaveURL(/\/welcome\/$/);
    await expect(page.getByRole('heading', { name: 'Record. Transcribe. Summarise. All on your device.' })).toBeVisible();
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae5b-welcome-${scheme}.png` });
    await page.getByRole('button', { name: 'Get started' }).click();
    await expect(page.getByRole('heading', { name: 'A speech model' })).toBeVisible();
    await expect(page.getByText('You can carry on while it downloads.')).toBeVisible();
    await page.getByRole('button', { name: 'Next' }).click();
    await expect(page.getByRole('heading', { name: 'What the Mac asks you' })).toBeVisible();
    await expect(page.getByRole('group', { name: 'Microphone' })).toBeVisible();
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae5b-welcome-permissions-${scheme}.png` });
    await page.getByRole('button', { name: 'Start using Chatterleaf' }).click();
    await expect(page.getByRole('heading', { name: 'Record & Transcribe' })).toBeVisible();
    const sets = (await moreCalls(page)).filter((c) => c.cmd === 'onboarding_set').map((c) => c.args);
    expect(sets).toEqual([
      { step: 2, completed: false },
      { step: 3, completed: false },
      { step: 4, completed: true },
    ]);
  });
}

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

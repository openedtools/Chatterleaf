import { expect, test, type Page } from '@playwright/test';
import { mockCore } from './mock-core';
import { mockAe6Release as mockAe6, type Ae6ReleaseState as Ae6State } from './mock-ae6-release';

// AE6: updates install with a click and never by themselves, the daily check is off until turned
// on, About shows the licence and the third-party notices, and the sidebar shows the real version.

const state = (page: Page) => page.evaluate(() => (window as unknown as { __ae6Release: Ae6State }).__ae6Release);
const checks = (page: Page) =>
  page.evaluate(() => (window as unknown as { __settings: { calls: { cmd: string }[] } }).__settings.calls.filter((c) => c.cmd === 'check_for_update').length);
const offer = (page: Page, available: string | null) =>
  page.addInitScript((available) => {
    const set = () => {
      const s = (window as unknown as { __settings?: { update: unknown } }).__settings;
      if (s) s.update = { available, notes: available ? 'Made-up notes: a tidier sidebar.' : null };
      else setTimeout(set, 0);
    };
    set();
  }, available);

test('the sidebar shows the real version', async ({ page }) => {
  await mockCore(page);
  await mockAe6(page, { version: '0.15.2' });
  await page.goto('/');
  await expect(page.getByTestId('app-version')).toHaveText('Chatterleaf 0.15.2');
  await expect(page.locator('.side-foot')).not.toContainText('preview');
});

test('nothing is asked at start while the daily check is off, which it is unless turned on', async ({ page }) => {
  await mockCore(page);
  await mockAe6(page);
  await offer(page, '0.16.0');
  await page.goto('/');
  await expect(page.getByTestId('app-version')).toHaveText('Chatterleaf 0.15.0');
  await page.waitForTimeout(300);
  expect(await checks(page)).toBe(0);
  await expect(page.getByRole('status', { name: 'A newer version' })).toHaveCount(0);

  await page.goto('/settings/?section=about');
  const daily = page.getByRole('switch', { name: 'Check once a day' });
  await expect(daily).toHaveAttribute('aria-checked', 'false');
  await daily.click();
  await expect(daily).toHaveAttribute('aria-checked', 'true');
  expect(await page.evaluate(() => localStorage.getItem('quire:auto-update-check'))).toBe('true');
  expect(await checks(page)).toBe(0);
});

test('the daily check asks once a day at start, and installs only with a click', async ({ page }) => {
  await page.addInitScript(() => {
    if (!sessionStorage.getItem('seeded')) {
      localStorage.setItem('quire:auto-update-check', 'true');
      sessionStorage.setItem('seeded', '1');
    }
  });
  await mockCore(page);
  await mockAe6(page);
  await offer(page, '0.16.0');
  await page.goto('/');
  const notice = page.getByRole('status', { name: 'A newer version' });
  await expect(notice).toContainText('Chatterleaf 0.16.0 is out.');
  await expect(notice.getByTestId('release-notes')).toContainText('tidier sidebar');
  expect(await checks(page)).toBe(1);
  expect((await state(page)).calls.some((c) => c.cmd === 'update_install')).toBe(false);

  // Not now does nothing
  await notice.getByRole('button', { name: 'Not now' }).click();
  await expect(notice).toHaveCount(0);
  expect((await state(page)).calls.some((c) => c.cmd === 'update_install')).toBe(false);

  // Checked within the day: not asked again at the next start
  const last = await page.evaluate(() => Number(localStorage.getItem('quire:last-update-check')));
  expect(last).toBeGreaterThan(0);
  await page.goto('/people/');
  await page.waitForTimeout(300);
  expect(await checks(page)).toBe(0);
  await expect(page.getByRole('status', { name: 'A newer version' })).toHaveCount(0);
});

test('About installs with a click, and says why it cannot during a recording', async ({ page }) => {
  await mockCore(page);
  await mockAe6(page);
  await offer(page, '0.16.0');
  await page.goto('/settings/?section=about');
  await page.getByRole('button', { name: 'Check for updates' }).click();
  const updates = page.getByRole('group', { name: 'Updates' });
  await expect(updates.getByRole('status')).toHaveText('Chatterleaf 0.16.0 is out.');
  await expect(updates.getByTestId('release-notes')).toContainText('tidier sidebar');

  await page.evaluate(() => {
    (window as unknown as { __ae6Release: Ae6State }).__ae6Release.blocked = 'Finish the recording first. Installing restarts Chatterleaf.';
  });
  await updates.getByRole('button', { name: 'Install and restart' }).click();
  await expect(updates.getByRole('alert')).toHaveText('Finish the recording first. Installing restarts Chatterleaf.');
  expect((await state(page)).calls.map((c) => c.cmd)).toEqual(['update_blocked']);

  await page.evaluate(() => {
    const s = (window as unknown as { __ae6Release: Ae6State }).__ae6Release;
    s.blocked = null;
    s.installError = 'The update could not be downloaded. Check the internet connection and try again.';
  });
  await updates.getByRole('button', { name: 'Install and restart' }).click();
  await expect(updates.getByRole('alert')).toContainText('could not be downloaded');
  expect((await state(page)).calls.map((c) => c.cmd)).toEqual(['update_blocked', 'update_blocked', 'update_install']);
  await expect(updates.getByRole('button', { name: 'Install and restart' })).toBeEnabled();
});

test('About shows the licence and the third-party notices', async ({ page }) => {
  await mockCore(page);
  await mockAe6(page);
  await page.goto('/settings/?section=about');
  const notices = page.getByRole('group', { name: 'Third-party notices' });
  await notices.getByRole('button', { name: 'Read the notices' }).click();
  await expect(page.getByRole('region', { name: 'Third-party notices' })).toContainText('MIT License');
  await expect(notices.getByRole('button', { name: 'Hide the notices' })).toHaveAttribute('aria-expanded', 'true');
  await page.getByRole('group', { name: 'Licence' }).getByRole('button', { name: 'Read the licence' }).click();
  await expect(page.getByRole('region', { name: 'Licence' })).toContainText('GNU AFFERO GENERAL PUBLIC LICENSE');
  await page.getByRole('group', { name: 'Licence' }).getByRole('button', { name: 'Hide the licence' }).click();
  await expect(page.getByTestId('about-text')).toHaveCount(0);
});

import { expect, test, type Page } from '@playwright/test';
import path from 'node:path';

const MOCK = path.join(__dirname, 'mock-tauri.js');

async function open(page: Page, update?: { version: string; body: string }) {
  if (update) await page.addInitScript((u) => { (window as unknown as { __mockUpdate: unknown }).__mockUpdate = u; }, update);
  await page.addInitScript({ path: MOCK });
  await page.goto('/');
  await page.waitForLoadState('networkidle');
  await page.waitForTimeout(800);
  await page.getByRole('button', { name: 'About Chatterleaf' }).first().click();
}

const calls = (page: Page) => page.evaluate(() => (window as unknown as { __mockCalls: string[] }).__mockCalls);

test('no update request is made until the button is pressed, and the automatic switch is off', async ({ page }) => {
  await open(page);
  await expect(page.getByRole('checkbox', { name: /Check for updates automatically/ })).not.toBeChecked();
  expect(await calls(page)).not.toContain('plugin:updater|check');
  await page.getByRole('button', { name: 'Check for updates' }).click();
  await expect(page.getByText('You have the latest version.')).toBeVisible();
  expect(await calls(page)).toContain('plugin:updater|check');
});

test('a newer version shows its notes; Install and restart downloads it, Not now does not', async ({ page }) => {
  await open(page, { version: '0.9.0', body: 'A tidier live transcript.' });
  await page.getByRole('button', { name: 'Check for updates' }).click();
  const found = page.getByTestId('update-found');
  await expect(found).toContainText('Version 0.9.0 is available.');
  await expect(found).toContainText('A tidier live transcript.');
  await found.getByRole('button', { name: 'Not now' }).click();
  await expect(found).toHaveCount(0);
  expect(await calls(page)).not.toContain('plugin:updater|download');
  await page.getByRole('button', { name: 'Check for updates' }).click();
  await page.getByRole('button', { name: 'Install and restart' }).click();
  await expect.poll(() => calls(page)).toContain('plugin:updater|install');
  expect(await calls(page)).toContain('plugin:updater|download');
  await expect.poll(() => calls(page)).toContain('plugin:process|restart');
});

test('a recording that starts during the download stops the install; it installs once the recording ends', async ({ page }) => {
  await page.addInitScript(() => { (window as unknown as { __recordDuringDownload: boolean }).__recordDuringDownload = true; });
  await open(page, { version: '0.9.0', body: 'A tidier live transcript.' });
  await page.getByRole('button', { name: 'Check for updates' }).click();
  await page.getByRole('button', { name: 'Install and restart' }).click();
  const found = page.getByTestId('update-found');
  await expect(found).toContainText('Finish the recording first');
  expect(await calls(page)).not.toContain('plugin:updater|install');
  expect(await calls(page)).not.toContain('plugin:process|restart');
  await page.evaluate(() => { (window as unknown as { __mockRecording: boolean }).__mockRecording = false; });
  await found.getByRole('button', { name: 'Install and restart' }).click();
  await expect.poll(() => calls(page)).toContain('plugin:updater|install');
  expect((await calls(page)).filter((c) => c === 'plugin:updater|download').length).toBe(1);
});

test('the automatic switch is remembered', async ({ page }) => {
  await open(page);
  const box = page.getByRole('checkbox', { name: /Check for updates automatically/ });
  await box.check();
  await page.reload();
  await page.waitForLoadState('networkidle');
  await page.getByRole('button', { name: 'About Chatterleaf' }).first().click();
  await expect(page.getByRole('checkbox', { name: /Check for updates automatically/ })).toBeChecked();
});

test('during a recording the update cannot be installed', async ({ page }) => {
  await page.addInitScript((u) => { (window as unknown as { __mockUpdate: unknown }).__mockUpdate = u; }, { version: '0.9.0', body: 'Notes' });
  await page.addInitScript({ path: MOCK });
  await page.goto('/');
  await page.waitForLoadState('networkidle');
  await page.waitForTimeout(800);
  await page.getByRole('main').getByRole('button', { name: 'Start recording' }).click();
  const gotIt = page.getByRole('button', { name: 'Got it' });
  if (await gotIt.isVisible().catch(() => false)) await gotIt.click();
  await expect(page.getByRole('button', { name: /Stop recording/ })).toBeVisible();
  await page.getByRole('button', { name: 'About Chatterleaf' }).first().click();
  await page.getByRole('button', { name: 'Check for updates' }).click();
  await expect(page.getByText('Finish the recording first.')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Install and restart' })).toBeDisabled();
});

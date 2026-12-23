import { expect, test } from '@playwright/test';
import { mockCore } from './mock-core';
import { mockMore, moreCalls } from './mock-ae5b';

// Plan AE5b settings: Transcript only, where recordings are saved (a cloud-synced folder is named
// first), and the language of the meetings.

const SHOTS = process.env.SHOTS_DIR;

for (const scheme of ['light', 'dark'] as const) {
  test(`a folder a cloud service syncs is named before it is used (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await mockCore(page);
    await mockMore(page);
    await page.goto('/settings/?section=recording');
    const where = page.getByRole('group', { name: 'Save recordings in' });
    await expect(where).toContainText("Chatterleaf's own folder (/fictional/Chatterleaf/recordings)");
    await where.getByRole('button', { name: 'Choose a folder' }).click();
    const ask = page.getByRole('group', { name: 'This folder is synced by Dropbox' });
    await expect(ask).toContainText('would be uploaded to Dropbox');
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae5b-settings-folder-${scheme}.png` });
    expect((await moreCalls(page)).some((c) => c.cmd === 'recordings_folder_set')).toBe(false);
    await ask.getByRole('button', { name: 'Use this folder' }).click();
    await expect(where).toContainText('/fictional/Dropbox/Meetings');
    await expect(page.getByText('This folder is synced by Dropbox, so recordings saved in it are uploaded there.')).toBeVisible();
    await where.getByRole('button', { name: "Use Chatterleaf's own folder" }).click();
    await expect(where).toContainText("Chatterleaf's own folder");
    expect((await moreCalls(page)).filter((c) => c.cmd === 'recordings_folder_set').map((c) => c.args.path)).toEqual(['/fictional/Dropbox/Meetings', null]);
  });
}

test('a folder that stays on this computer is used at once; Keep the current one changes nothing', async ({ page }) => {
  await mockCore(page);
  await mockMore(page);
  await page.goto('/settings/?section=recording');
  await page.getByRole('button', { name: 'Choose a folder' }).click();
  await page.getByRole('button', { name: 'Keep the current one' }).click();
  expect((await moreCalls(page)).some((c) => c.cmd === 'recordings_folder_set')).toBe(false);
  await page.evaluate(() => ((window as unknown as { __ae5b: { folderPick: unknown } }).__ae5b.folderPick = { path: '/fictional/Meetings', cloud: null }));
  await page.getByRole('button', { name: 'Choose a folder' }).click();
  await expect(page.getByRole('group', { name: 'Save recordings in' })).toContainText('/fictional/Meetings');
});

test('Transcript only and the language are set in Settings too', async ({ page }) => {
  await mockCore(page);
  await mockMore(page);
  await page.goto('/settings/?section=recording');
  await page.getByRole('switch', { name: 'Transcript only: do not save audio' }).click();
  expect(await moreCalls(page)).toContainEqual({ cmd: 'recording_set_transcript_only', args: { on: true } });
  // Words as they are spoken: off in this stand-in overview, turned on here
  await page.getByRole('switch', { name: 'Show words as they are spoken' }).click();
  expect(await moreCalls(page)).toContainEqual({ cmd: 'recording_set_live_preview', args: { on: true } });
  // Kept ready unless turned off
  const ready = page.getByRole('switch', { name: 'Keep the speech model ready' });
  await expect(ready).toHaveAttribute('aria-checked', 'true');
  await ready.click();
  expect(await moreCalls(page)).toContainEqual({ cmd: 'recording_set_keep_model_ready', args: { on: false } });
  await page.goto('/settings/?section=transcription');
  await page.getByRole('group', { name: 'Language of your meetings' }).getByLabel('Language').selectOption('fr');
  expect(await page.evaluate(() => localStorage.getItem('primaryLanguage'))).toBe('fr');
});

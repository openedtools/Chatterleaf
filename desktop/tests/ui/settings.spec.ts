import { expect, test, type Page } from '@playwright/test';
import { mockCore } from './mock-core';

// Settings (plan AE5, concept C): sections on the left, one sheet open, a search that jumps to a
// setting, and the privacy sentence whose parts open the setting behind them.

const SHOTS = process.env.SHOTS_DIR;

const sentenceOf = (page: Page) => page.getByRole('region', { name: 'Privacy' }).getByTestId('privacy-sentence');
const nav = (page: Page) => page.getByRole('navigation', { name: 'Settings sections' });
const calls = (page: Page) => page.evaluate(() => (window as unknown as { __settings: { calls: { cmd: string; args: unknown }[] } }).__settings.calls);

const SECTIONS: [string, string[]][] = [
  ['Recording', ['Microphone', "Also record the computer's sound"]],
  ['Transcription', ['Speech model', 'Show unsure words']],
  ['Summaries', ['Who writes summaries', 'Name meetings automatically']],
  ['Library', ['Recordings', 'Speech models', 'Meeting library']],
  ['Privacy', ['Send to cloud services', 'Keep recordings', 'Remind me to tell people']],
  ['Connections', ['Let Claude read my meetings']],
  ['About', ['Version', 'Updates', 'Licence']],
];

test('every section opens with its settings, each explained in a line', async ({ page }) => {
  await mockCore(page);
  await page.goto('/');
  await page.getByRole('navigation', { name: 'Library' }).getByRole('link', { name: 'Settings' }).click();
  await expect(page.getByRole('heading', { level: 1, name: 'Settings' })).toBeVisible();
  // The Models page is gone from the sidebar; an old link lands in Transcription
  await expect(page.getByRole('navigation', { name: 'Library' }).getByRole('link', { name: 'Models' })).toHaveCount(0);
  await expect(nav(page).getByRole('button', { name: 'Recording' })).toHaveAttribute('aria-current', 'page');

  for (const [section, settings] of SECTIONS) {
    await nav(page).getByRole('button', { name: section }).click();
    await expect(nav(page).getByRole('button', { name: section })).toHaveAttribute('aria-current', 'page');
    const sheet = page.getByRole('region', { name: section });
    await expect(sheet.getByRole('heading', { level: 2, name: section })).toBeVisible();
    for (const name of settings) {
      const row = sheet.getByRole('group', { name, exact: true });
      await expect(row).toBeVisible();
      await expect(row.locator('.setting-hint')).not.toBeEmpty();
    }
  }
  await page.goto('/models/');
  await expect(page).toHaveURL(/\/settings\/\?section=transcription/);
  await expect(page.getByRole('region', { name: 'Transcription' })).toBeVisible();
});

test('Recording holds the microphone and the computer’s sound', async ({ page }) => {
  await mockCore(page);
  await page.goto('/settings/?section=recording');
  const sheet = page.getByRole('region', { name: 'Recording' });
  const mic = sheet.getByRole('combobox', { name: 'Microphone' });
  await expect(mic).toHaveValue('Desk microphone');
  await mic.selectOption('Built-in microphone');
  const recCalls = await page.evaluate(() => (window as unknown as { __rec: { calls: { cmd: string; args: { name: string } }[] } }).__rec.calls);
  expect(recCalls.find((c) => c.cmd === 'recording_set_microphone')?.args.name).toBe('Built-in microphone');
  const system = sheet.getByRole('switch', { name: "Also record the computer's sound" });
  await expect(system).toHaveAttribute('aria-checked', 'true');
  await system.click();
  await expect.poll(async () => (await page.evaluate(() => (window as unknown as { __rec: { calls: { cmd: string }[] } }).__rec.calls)).some((c) => c.cmd === 'recording_set_system_audio')).toBe(true);
});

test('search lists matching settings, dims other sections, and jumps to the one chosen', async ({ page }) => {
  await mockCore(page);
  await page.goto('/settings/');
  const search = page.getByRole('searchbox', { name: 'Search settings' });
  await search.fill('delete');
  const results = page.getByRole('region', { name: 'Search results' });
  await expect(results.getByRole('button').first()).toContainText('Keep recordings');
  await expect(nav(page).getByRole('button', { name: 'Privacy' })).not.toHaveAttribute('data-dim');
  await expect(nav(page).getByRole('button', { name: 'About' })).toHaveAttribute('data-dim', 'true');
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae5-settings-search-light.png` });

  // Enter opens the best match, lit, with its control focused
  await search.press('Enter');
  await expect(search).toHaveValue('');
  const privacy = page.getByRole('region', { name: 'Privacy' });
  const row = privacy.getByRole('group', { name: 'Keep recordings', exact: true });
  await expect(row).toHaveClass(/lit/);
  await expect(page).toHaveURL(/section=privacy/);

  // Words that are not in the name still find it; a click opens it
  await search.fill('api key');
  await results.getByRole('button', { name: /Who writes summaries/ }).click();
  await expect(page.getByRole('region', { name: 'Summaries' }).getByRole('radiogroup', { name: 'Who writes summaries' })).toBeVisible();

  // Nothing found says so; Escape clears; Command F comes back to the search
  await search.fill('zebra');
  await expect(results).toContainText('Nothing matches');
  await search.press('Escape');
  await expect(search).toHaveValue('');
  await page.getByRole('region', { name: 'Summaries' }).click();
  await page.keyboard.press('ControlOrMeta+f');
  await expect(search).toBeFocused();
});

test('Privacy opens with one sentence; each part opens the setting behind it', async ({ page }) => {
  await mockCore(page);
  await page.goto('/settings/?section=privacy');
  const sentence = sentenceOf(page);
  await expect(sentence).toHaveText(
    'Speech is turned into text on this computer, summaries are not set up yet, recordings keep their audio for 7 days, and nothing is sent to cloud services.',
  );
  await sentence.getByRole('button', { name: 'recordings keep their audio for 7 days' }).click();
  await expect(page.getByRole('group', { name: 'Keep recordings', exact: true })).toHaveClass(/lit/);
  await sentence.getByRole('button', { name: 'nothing is sent to cloud services' }).click();
  await expect(page.getByRole('switch', { name: 'Send to cloud services' })).toBeFocused();
  await sentence.getByRole('button', { name: 'on this computer' }).click();
  await expect(page.getByRole('region', { name: 'Transcription' }).getByRole('group', { name: 'Speech model', exact: true })).toHaveClass(/lit/);
  await page.goto('/settings/?section=privacy');
  await sentenceOf(page).getByRole('button', { name: 'summaries are not set up yet' }).click();
  await expect(page.getByRole('region', { name: 'Summaries' })).toBeVisible();

  // Choosing a model and allowing cloud changes the sentence
  await page.getByRole('radio', { name: /Built-in model/ }).check();
  await nav(page).getByRole('button', { name: 'Privacy' }).click();
  await expect(sentenceOf(page)).toContainText('summaries are written on this computer');
});

test('keep recordings: a choice saves at once; applying to recordings kept now counts first', async ({ page }) => {
  await mockCore(page);
  await page.goto('/settings/?section=privacy');
  const keep = page.getByRole('radiogroup', { name: 'Keep recordings' });
  await expect(keep.getByRole('radio', { name: /For 7 days/ })).toBeChecked();
  await expect(keep.getByRole('radio').first()).toHaveAccessibleName(/Until I delete them/);
  await keep.getByRole('radio', { name: /For 24 hours/ }).check();
  await expect(sentenceOf(page)).toContainText('recordings keep their audio for 24 hours');

  await page.getByRole('button', { name: 'Keep the recordings I already have for 24 hours too' }).click();
  const ask = page.getByRole('group', { name: 'Apply to the recordings you have?' });
  await expect(ask).toContainText(
    '3 recordings with audio (180 MB) would keep it for 24 hours. These 2 are already older than that, so their audio goes to the Bin straight away: Seed swap, Pond committee.',
  );
  // Recordings marked to keep are left out unless included, and then named too
  const include = ask.getByRole('checkbox', { name: /Include the 1 recording marked to keep its audio/ });
  await expect(include).not.toBeChecked();
  await include.check();
  await expect(ask).toContainText('These 3 are already older than that');
  await expect(ask).toContainText('Heron count');
  let asked = await calls(page);
  expect(asked.some((c) => c.cmd === 'retention_apply')).toBe(false);
  await ask.getByRole('button', { name: 'Apply' }).click();
  await expect(ask).toHaveCount(0);
  asked = await calls(page);
  expect(asked.filter((c) => c.cmd === 'retention_apply')).toEqual([{ cmd: 'retention_apply', args: { setting: 'h24', includeKept: true } }]);

  // Many due at once wait for a yes, named; the clock going back pauses
  await page.evaluate(() =>
    (window as unknown as { __settings: { hold: (h: [string, string][]) => void } }).__settings.hold([
      ['meeting-a', 'Seed swap'],
      ['meeting-b', 'Pond committee'],
    ]),
  );
  const held = page.getByRole('group', { name: 'Recordings waiting for a yes' });
  await expect(held).toContainText('Seed swap, Pond committee');
  await held.getByRole('button', { name: 'Delete their audio' }).click();
  await expect(held).toHaveCount(0);
  // Keeping a held batch keeps those recordings and leaves the setting alone
  await page.evaluate(() =>
    (window as unknown as { __settings: { hold: (h: [string, string][]) => void } }).__settings.hold([['meeting-c', 'Heron count']]),
  );
  await held.getByRole('button', { name: 'Keep these recordings' }).click();
  await expect(held).toHaveCount(0);
  await expect(keep.getByRole('radio', { name: /For 24 hours/ })).toBeChecked();
  expect((await calls(page)).filter((c) => c.cmd === 'retention_set' && (c.args as { setting?: string }).setting === 'keep')).toEqual([]);
  expect((await calls(page)).some((c) => c.cmd === 'retention_keep_held')).toBe(true);
  await page.evaluate(() => (window as unknown as { __settings: { clockBack: () => void } }).__settings.clockBack());
  const paused = page.getByRole('group', { name: 'Deleting is paused' });
  await paused.getByRole('button', { name: 'The date and time are right' }).click();
  await expect(paused).toHaveCount(0);
});

test('a yes to deleting audio says when it waits, and why when it could not', async ({ page }) => {
  await mockCore(page);
  await page.goto('/settings/?section=privacy');
  type Mock = { __settings: { hold: (h: [string, string][]) => void; cleanUp: () => void; finish: (refused: string | null) => void } };
  const cleanUpGoing = () => page.evaluate(() => (window as unknown as Mock).__settings.cleanUp());
  const finish = (refused: string | null) => page.evaluate((r) => (window as unknown as Mock).__settings.finish(r), refused);
  const waits = page.getByText('this waits for it, up to a minute');
  const keep = page.getByRole('radiogroup', { name: 'Keep recordings' });
  await keep.getByRole('radio', { name: /For 24 hours/ }).check();

  await cleanUpGoing();
  await page.getByRole('button', { name: 'Keep the recordings I already have for 24 hours too' }).click();
  await page.getByRole('button', { name: 'Apply' }).click();
  await expect(waits).toBeVisible();
  await expect(keep.getByRole('radio', { name: /For 7 days/ })).toBeDisabled();
  await finish(null);
  await expect(waits).toHaveCount(0);
  await expect(keep.getByRole('radio', { name: /For 7 days/ })).toBeEnabled();

  await page.evaluate(() => (window as unknown as Mock).__settings.hold([['meeting-a', 'Seed swap']]));
  const held = page.getByRole('group', { name: 'Recordings waiting for a yes' });
  const yes = held.getByRole('button', { name: 'Delete their audio' });
  await cleanUpGoing();
  await yes.click();
  await expect(waits).toBeVisible();
  await expect(yes).toBeDisabled();
  await expect(held.getByRole('button', { name: 'Keep these recordings' })).toBeDisabled();
  await finish('Not while speakers are being detected: detection is reading a recording. Try again when it is done.');
  await expect(page.getByRole('alert').filter({ hasText: 'Not while speakers are being detected' })).toBeVisible();
  await expect(waits).toHaveCount(0);
  // Still waiting for a yes, which works once nothing is in the way
  await yes.click();
  await expect(held).toHaveCount(0);
  await expect(page.getByRole('alert').filter({ hasText: 'Not while speakers' })).toHaveCount(0);
});

test('switches save at once: the reminder, automatic names, unsure words', async ({ page }) => {
  await mockCore(page);
  await page.goto('/settings/?section=privacy');
  const reminder = page.getByRole('switch', { name: 'Remind me to tell people' });
  await expect(reminder).toHaveAttribute('aria-checked', 'true');
  await reminder.click();
  await expect(reminder).toHaveAttribute('aria-checked', 'false');
  await nav(page).getByRole('button', { name: 'Summaries' }).click();
  const names = page.getByRole('switch', { name: 'Name meetings automatically' });
  await names.click();
  await expect(names).toHaveAttribute('aria-checked', 'false');
  expect((await calls(page)).filter((c) => c.cmd !== 'retention_preview')).toEqual([
    { cmd: 'set_reminder_on', args: { on: false } },
    { cmd: 'set_auto_name', args: { on: false } },
  ]);
  await nav(page).getByRole('button', { name: 'Transcription' }).click();
  const dots = page.getByRole('switch', { name: 'Show unsure words' });
  await dots.click();
  await expect(dots).toHaveAttribute('aria-checked', 'false');
  await page.reload();
  await expect(page.getByRole('switch', { name: 'Show unsure words' })).toHaveAttribute('aria-checked', 'false');
});

test('Library shows the folders; About checks for updates only when asked', async ({ page }) => {
  await mockCore(page);
  await page.goto('/settings/?section=library');
  const recordings = page.getByRole('group', { name: 'Recordings', exact: true });
  await expect(recordings).toContainText('/Made Up/Chatterleaf/recordings');
  await recordings.getByRole('button', { name: /Show in/ }).click();
  expect(await calls(page)).toEqual([{ cmd: 'show_folder', args: { which: 'recordings' } }]);

  await nav(page).getByRole('button', { name: 'About' }).click();
  await expect(page.getByRole('group', { name: 'Version', exact: true })).toContainText('Chatterleaf 0.1.0');
  expect((await calls(page)).some((c) => c.cmd === 'check_for_update')).toBe(false);
  await page.getByRole('button', { name: 'Check for updates' }).click();
  await expect(page.getByRole('group', { name: 'Updates' }).getByRole('status')).toHaveText('You have the latest version.');
  await page.evaluate(() => {
    (window as unknown as { __settings: { update: unknown } }).__settings.update = { available: '0.15.0', notes: 'Made-up notes' };
  });
  await page.getByRole('button', { name: 'Check for updates' }).click();
  await expect(page.getByRole('group', { name: 'Updates' }).getByRole('status')).toContainText('Chatterleaf 0.15.0 is out.');

  await nav(page).getByRole('button', { name: 'Connections' }).click();
  await expect(page.getByRole('switch', { name: 'Let Claude read my meetings' })).toBeDisabled();
});

for (const scheme of ['light', 'dark'] as const) {
  test(`looks like the chosen concept, light and dark (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await mockCore(page);
    await page.goto('/settings/?section=recording');
    await expect(page.getByRole('combobox', { name: 'Microphone' })).toHaveValue('Desk microphone');
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae5-settings-recording-${scheme}.png` });
    await nav(page).getByRole('button', { name: 'Privacy' }).click();
    await expect(sentenceOf(page)).toBeVisible();
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae5-settings-privacy-${scheme}.png` });
    await nav(page).getByRole('button', { name: 'Summaries' }).click();
    await page.getByRole('radio', { name: /Built-in model/ }).check();
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae5-settings-summaries-${scheme}.png` });
  });
}

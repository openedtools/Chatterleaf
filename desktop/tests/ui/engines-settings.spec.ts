import { expect, test, type Page } from '@playwright/test';
import { mockMore } from './mock-ae5b';
import { mockCore } from './mock-core';
import { engineCalls, mockEngines } from './mock-engines';
import { mockSpeakers } from './mock-speakers';

// Parity, speech engines and settings: Replace everywhere, notifications, the one-time cloud
// notice, links to the pages behind things, the name format, "More about this" and the download
// notices in the corner.

const SHOTS = process.env.SHOTS_DIR;
const POND = 'meeting-pond-committee';
const shot = async (page: Page, name: string) => {
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/engines-${name}.png` });
};
const speech = (page: Page, e: Record<string, unknown>) => page.evaluate((e) => (window as unknown as { __speech: { emit: (e: unknown) => void } }).__speech.emit(e), e);

for (const scheme of ['light', 'dark'] as const) {
  test(`Replace everywhere changes lines the check did not flag, and one Undo takes it all back (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await mockCore(page);
    await mockEngines(page);
    await page.goto(`/meeting/?id=${POND}`);
    const transcript = page.getByRole('region', { name: 'Transcript' });
    await transcript.getByRole('button', { name: 'Check transcript' }).click();
    const text = 'First up, the benches. I think two would be a good number, placed by the pond.';
    const only = "I can't do it myself, so Priya, could you arrange the repair?";
    await page.evaluate((e) => (window as unknown as { __check: { emit: (e: unknown) => void } }).__check.emit(e), {
      meeting_id: POND,
      state: 'done',
      suggestions: [
        { line_id: 'line-01', start: 134, line_text: text, lead: 'First up, the ', at: 14, find: 'benches', replace: 'seats', reason: 'the club calls them seats' },
        { line_id: 'line-05', start: 903, line_text: only, lead: only.slice(0, only.indexOf('arrange the repair')), at: only.indexOf('arrange the repair'), find: 'arrange the repair', replace: 'book the repair', reason: 'a guess' },
      ],
    });
    const fixes = transcript.getByRole('region', { name: 'Suggested fixes' });
    // Offered only where other lines hold the words
    await expect(fixes.getByRole('button', { name: 'Replace everywhere' })).toHaveCount(1);
    await shot(page, `replace-everywhere-${scheme}`);
    await fixes.getByRole('listitem', { name: 'benches to seats' }).getByRole('button', { name: 'Replace everywhere' }).click();
    await expect(transcript.locator('#line-line-01')).toContainText('First up, the seats.');
    await expect(transcript.locator('#line-line-02')).toContainText('two seats then');
    await expect(transcript.locator('#line-line-02')).toContainText('Edited');
    await expect(transcript).not.toContainText('benches.');
    expect((await engineCalls(page)).at(-1)).toEqual({ cmd: 'transcript_replace_everywhere', args: { meetingId: POND, find: 'benches', replace: 'seats' } });
    await transcript.getByRole('button', { name: 'Undo all' }).click();
    await expect(transcript.locator('#line-line-01')).toContainText('First up, the benches.');
    await expect(transcript.locator('#line-line-02')).toContainText('two benches then');
    await expect(transcript.locator('#line-line-02')).not.toContainText('Edited');
  });

  test(`Settings: notifications, the name format with its preview, and more folded under a setting (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await mockCore(page);
    await mockEngines(page);
    await page.goto('/settings/?section=general');
    const bell = page.getByRole('switch', { name: 'Notify me when a recording starts and ends' });
    await expect(bell).toHaveAttribute('aria-checked', 'false');
    await bell.click();
    await expect(bell).toHaveAttribute('aria-checked', 'true');
    expect((await engineCalls(page)).at(-1)).toEqual({ cmd: 'set_notifications_on', args: { on: true } });
    const row = page.getByRole('group', { name: 'Notify me when a recording starts and ends' });
    await expect(row.getByText(/lock/)).toBeHidden();
    const more = row.getByText('More about this');
    await more.focus();
    await page.keyboard.press('Enter');
    await expect(row.getByText(/locked or shared screen/)).toBeVisible();
    await shot(page, `general-${scheme}`);

    await page.goto('/settings/?section=summaries');
    const format = page.getByRole('textbox', { name: 'Name format' });
    await expect(format).toHaveValue('{topic}');
    await format.focus();
    await format.evaluate((el) => (el as HTMLInputElement).setSelectionRange(0, 0));
    await page.getByRole('button', { name: 'Add date', exact: true }).click();
    await expect(format).toHaveValue('{date} {topic}');
    await expect(page.getByText('A meeting now would be called 2026-11-03 Budget review')).toBeVisible();
    await expect.poll(async () => (await engineCalls(page)).at(-1)).toEqual({ cmd: 'set_name_format', args: { format: '{date} {topic}' } });
    await page.getByRole('group', { name: 'Name format' }).scrollIntoViewIfNeeded();
    await shot(page, `name-format-${scheme}`);
    // An emptied format is the topic alone
    await format.fill('');
    await format.press('Enter');
    await expect(format).toHaveValue('{topic}');
  });

  test(`the cloud notice names the service, once, on Home, and one click turns cloud off (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await mockCore(page);
    await mockEngines(page, { cloudNotice: 'Claude' });
    await page.goto('/');
    const notice = page.getByRole('complementary', { name: 'Cloud services are on' });
    await expect(notice).toContainText('You already use Claude');
    await shot(page, `cloud-notice-${scheme}`);
    await notice.getByRole('button', { name: 'Turn cloud services off' }).click();
    await expect(notice).toHaveCount(0);
    expect((await engineCalls(page)).at(-1)).toEqual({ cmd: 'cloud_notice_answer', args: { keepOn: false } });
    await page.reload();
    await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
    await expect(notice).toHaveCount(0);
  });

  test(`a model download shows in the corner on other pages, can be hidden and stopped, and says when it ends (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await mockCore(page);
    await mockEngines(page);
    await page.goto('/');
    await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
    const model = await page.evaluate(() => (window as unknown as { __TAURI_INTERNALS__: { invoke: (c: string) => Promise<{ models: { id: string; label: string; size: number }[] }> } }).__TAURI_INTERNALS__.invoke('speech_models').then((v) => v.models.find((m) => m.id.includes('v2') || m.id.includes('small'))!));
    const at = (state: string, share: number, message: string | null = null) => speech(page, { model: model.id, state, done: Math.round(model.size * share), total: model.size, message });
    const toast = page.getByRole('region', { name: `Download: ${model.label}` });
    // The page listens a moment after it is drawn
    await expect(async () => {
      await at('downloading', 0.425);
      await expect(toast).toBeVisible({ timeout: 500 });
    }).toPass();
    await expect(toast).toContainText(`Downloading ${model.label}`);
    await expect(toast.getByRole('progressbar')).toHaveAttribute('aria-valuenow', '42');
    await shot(page, `download-${scheme}`);
    // Not over the page that shows it itself
    await page.getByRole('navigation', { name: 'Library' }).getByRole('link', { name: 'Settings' }).click();
    await expect(toast).toBeVisible();
    await page.getByRole('navigation', { name: 'Settings sections' }).getByRole('button', { name: 'Transcription' }).click();
    await expect(toast).toHaveCount(0);
    await page.getByRole('navigation', { name: 'Settings sections' }).getByRole('button', { name: 'General' }).click();
    // Hidden while it goes on; back when something happened
    await toast.getByRole('button', { name: 'Hide' }).click();
    await at('downloading', 0.6);
    await expect(toast).toHaveCount(0);
    await at('failed', 0.6, 'The connection was lost. Try the download again.');
    await expect(toast).toContainText('The connection was lost.');
    await expect(toast.getByRole('button', { name: 'Try again' })).toBeVisible();
    await at('downloading', 0.1);
    await expect(toast.getByRole('button', { name: 'Cancel' })).toBeVisible();
    await at('ready', 1);
    await expect(toast).toContainText(`${model.label} is ready.`);
    await expect(toast).toHaveCount(0);
  });
}

test('pages behind things open by name: the state guide, and each model where it comes from', async ({ page }) => {
  await mockCore(page);
  await mockSpeakers(page);
  await mockEngines(page);
  await page.goto('/consent/');
  await page.getByRole('button', { name: 'guide to recording in every state' }).click();
  expect((await engineCalls(page)).at(-1)).toEqual({ cmd: 'open_link', args: { which: 'recording-guide' } });
  await shot(page, 'consent');
  await page.goto('/settings/?section=transcription');
  const links = page.getByRole('button', { name: /^Source of .*, opens in the browser$/ });
  await expect(page.getByRole('button', { name: /^Source of Speaker model/ })).toBeVisible();
  expect(await links.count()).toBeGreaterThan(3);
  await links.first().click();
  expect((await engineCalls(page)).at(-1)).toMatchObject({ cmd: 'open_link', args: { which: expect.stringMatching(/^model:/) } });
  await shot(page, 'sources');
});

test('the first-run notice is on the welcome and can be read again under Privacy', async ({ page }) => {
  const words = 'For personal use. Do not record anything you are not allowed to record or keep on a personal computer.';
  await mockCore(page, { recorder: { noModel: true } });
  await mockMore(page, { firstRun: true });
  await page.goto('/');
  await expect(page.getByText(words)).toBeVisible();
  await shot(page, 'welcome');
  await page.goto('/settings/?section=privacy');
  await expect(page.getByRole('group', { name: 'What Chatterleaf is for' })).toContainText(words);
  await shot(page, 'privacy');
});

test('the corner notices and longer texts fit the smallest window', async ({ page }) => {
  await page.setViewportSize({ width: 720, height: 480 });
  await mockCore(page);
  await mockEngines(page, { cloudNotice: 'Claude' });
  await page.goto('/');
  const notice = page.getByRole('complementary', { name: 'Cloud services are on' });
  await expect(notice).toBeVisible();
  const box = (await notice.boundingBox())!;
  expect(box.x).toBeGreaterThanOrEqual(0);
  expect(box.y).toBeGreaterThanOrEqual(0);
  await page.goto('/settings/?section=summaries');
  await expect(page.getByRole('textbox', { name: 'Name format' })).toBeAttached();
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
});

for (const scheme of ['light', 'dark'] as const) {
  test(`Soniox waits for the cloud switch and a key, says it is sent the sound, and Privacy says so too (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await mockCore(page);
    await mockEngines(page, { cloudOn: true });
    await page.goto('/settings/?section=privacy');
    await page.getByRole('switch', { name: 'Send to cloud services' }).click();
    await expect(page.getByRole('group', { name: 'Allow cloud services?' })).toContainText('the sound of your live recordings goes there too');
    await page.getByRole('button', { name: 'Allow', exact: true }).click();
    const sections = page.getByRole('navigation', { name: 'Settings sections' });
    await sections.getByRole('button', { name: 'Transcription' }).click();
    const soniox = page.getByRole('radio', { name: /^Soniox/ });
    await expect(page.getByRole('radio', { name: /^This computer/ })).toBeChecked();
    await expect(page.getByText('Sends audio to Soniox.')).toBeVisible();
    await soniox.click();
    await expect(page.getByText('No key is saved yet, so recordings are transcribed on this computer.')).toBeVisible();
    await page.getByLabel('Soniox API key').fill('a-made-up-key');
    await page.getByRole('button', { name: 'Save key' }).click();
    await expect(page.getByLabel('Soniox API key')).toHaveValue('');
    await expect(page.getByLabel('Soniox API key')).toHaveAttribute('placeholder', 'Saved. Type to replace it.');
    await expect(page.getByText('No key is saved yet')).toHaveCount(0);

    const sheet = page.getByRole('table', { name: 'Speech to text services compared' });
    await expect(sheet.getByRole('row', { name: /Soniox/ })).toContainText('$0.12');
    await expect(sheet.getByRole('row', { name: /Groq/ })).toContainText('No live transcription');
    await expect(page.getByText(/Checked on 22 December 2026/)).toBeVisible();
    await sheet.getByRole('button', { name: /^Soniox/ }).click();
    expect((await engineCalls(page)).at(-1)).toEqual({ cmd: 'open_link', args: { which: 'price:soniox' } });
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/engines-soniox-${scheme}.png`, fullPage: true });
    if (SHOTS) {
      await page.locator('#setting-speech-prices').scrollIntoViewIfNeeded();
      await page.screenshot({ path: `${SHOTS}/engines-prices-${scheme}.png` });
    }
    await sections.getByRole('button', { name: 'Privacy' }).click();
    await expect(page.getByText('The sound of live recordings')).toBeVisible();
    await expect(page.getByRole('button', { name: 'goes to Soniox' })).toBeVisible();
  });
}

test('with cloud services off Soniox cannot be chosen, and the way to the switch is there', async ({ page }) => {
  await mockCore(page);
  await mockEngines(page);
  await page.goto('/settings/?section=transcription');
  await expect(page.getByRole('radio', { name: /^Soniox/ })).toBeDisabled();
  await expect(page.getByLabel('Soniox API key')).toHaveCount(0);
  await page.getByRole('button', { name: 'Cloud services are off. Change that under Privacy' }).click();
  await expect(page.getByRole('switch', { name: 'Send to cloud services' })).toBeVisible();
});

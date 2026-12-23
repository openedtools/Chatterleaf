import { expect, test, type Page } from '@playwright/test';
import { mockCore } from './mock-core';
import { mockMore } from './mock-ae5b';
import { mockSpeakers, type SpeakersMock } from './mock-speakers';

// Plan AE6, work package 5: speakers detected from a meeting's saved audio, the speaker model in
// Settings, "Detect speakers when a recording ends", and "This is really two people".

const POND = 'meeting-pond-committee';
const HERON = 'meeting-heron';
const SHOTS = process.env.SHOTS_DIR;

async function open(page: Page, options: SpeakersMock = {}) {
  await mockCore(page);
  await mockMore(page);
  await mockSpeakers(page, options);
}

const calls = (page: Page) => page.evaluate(() => (window as unknown as { __speakers: { calls: { cmd: string; args: Record<string, unknown> }[] } }).__speakers.calls);

async function openDialog(page: Page, meeting: string) {
  await page.goto(`/meeting/?id=${meeting}`);
  await page.getByRole('button', { name: 'More for this meeting' }).click();
  await page.getByRole('menuitem', { name: 'Detect speakers' }).click();
  return page.getByRole('dialog', { name: 'Detect speakers' });
}

for (const scheme of ['light', 'dark'] as const) {
  test(`the voice model is downloaded once, then two people are found (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await open(page);
    const dialog = await openDialog(page, POND);
    await expect(dialog.getByText('It runs on this computer and nothing is uploaded.')).toBeVisible();
    await expect(dialog.getByText(/First, a one-time download of the voice model \(27 MB\)/)).toBeVisible();
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae6-speakers-download-${scheme}.png` });
    await dialog.getByRole('button', { name: 'Download voice model' }).click();

    const people = dialog.getByLabel('How many people spoke?');
    await expect(people).toBeVisible();
    await expect(people).toHaveValue('');
    await expect(dialog.getByText('This replaces the current speaker labels.', { exact: false })).toBeVisible();
    await expect(dialog.getByLabel('Remember these voices to suggest names in future meetings')).toBeChecked();
    await people.selectOption({ label: '2 people' });
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae6-speakers-dialog-${scheme}.png` });
    await dialog.getByRole('button', { name: 'Detect speakers' }).click();
    await expect(dialog.getByRole('button', { name: 'Stop' })).toBeVisible();
    await expect(dialog.getByText(/Listening to the voices, line 6 of 11/)).toBeVisible();
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae6-speakers-progress-${scheme}.png` });
    await expect(dialog.getByText('Found 2 speakers across 11 lines.')).toBeVisible();
    expect(await calls(page)).toContainEqual({ cmd: 'speakers_detect', args: { meetingId: POND, people: 2, remember: true } });
    await dialog.getByRole('button', { name: 'Done' }).click();
    await expect(dialog).toHaveCount(0);
    // The page reads the meeting again: two numbered speakers taking turns
    const transcript = page.getByRole('region', { name: 'Transcript' });
    await expect(transcript.locator('#line-line-00 .who')).toHaveText('Speaker 1');
    await expect(transcript.locator('#line-line-01 .who')).toHaveText('Speaker 2');
  });
}

test('not sure estimates, and voices need not be remembered', async ({ page }) => {
  await open(page, { installed: true });
  const dialog = await openDialog(page, POND);
  await dialog.getByLabel('Remember these voices to suggest names in future meetings').uncheck();
  await dialog.getByRole('button', { name: 'Detect speakers' }).click();
  await expect(dialog.getByText('Found 2 speakers across 11 lines.')).toBeVisible();
  expect(await calls(page)).toContainEqual({ cmd: 'speakers_detect', args: { meetingId: POND, people: null, remember: false } });
});

for (const scheme of ['light', 'dark'] as const) {
  test(`a transcript-only meeting says why speakers cannot be detected (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await open(page, { installed: true, reasons: { [HERON]: 'This meeting was recorded as transcript only, so no audio was saved.' } });
    const dialog = await openDialog(page, HERON);
    await expect(dialog.getByRole('status')).toHaveText(/transcript only, so no audio was saved\. Speakers are found from a meeting.s saved audio/);
    await expect(dialog.getByRole('button', { name: 'Detect speakers' })).toHaveCount(0);
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae6-speakers-transcript-only-${scheme}.png` });
    await dialog.getByRole('button', { name: 'Cancel' }).click();
    await expect(dialog).toHaveCount(0);
    expect((await calls(page)).some((c) => c.cmd === 'speakers_detect')).toBe(false);
  });
}

test('a speaker who is really two people is told apart', async ({ page }) => {
  await open(page, { installed: true });
  await page.goto(`/meeting/?id=${POND}`);
  const timeline = page.getByRole('region', { name: 'Who spoke when' });
  await timeline.getByRole('button', { name: 'Name Sam' }).click();
  const form = timeline.getByRole('form', { name: 'Name Sam' });
  await form.getByRole('button', { name: 'This is really two people' }).click();
  expect(await calls(page)).toContainEqual({ cmd: 'speaker_two_people', args: { meetingId: POND, key: 'S1' } });
  await expect(timeline.getByRole('button', { name: 'Name Speaker 4' })).toBeVisible();
  const transcript = page.getByRole('region', { name: 'Transcript' });
  await expect(transcript.locator('#line-line-00 .who')).toHaveText('Sam');
});

for (const scheme of ['light', 'dark'] as const) {
  test(`Settings downloads the speaker model and turns on detection after recording (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await open(page);
    await page.goto('/settings/?section=transcription');
    const models = page.getByTestId('speaker-models');
    const row = models.getByRole('listitem', { name: 'Speaker model' });
    await expect(row.getByRole('status')).toHaveText('Not downloaded');
    const onSave = page.getByRole('switch', { name: 'Detect speakers when a recording ends' });
    await expect(onSave).toHaveAttribute('aria-checked', 'false');
    await row.getByRole('button', { name: 'Download' }).click();
    await expect(row.getByRole('status')).toHaveText('Downloaded');
    await onSave.click();
    await expect(onSave).toHaveAttribute('aria-checked', 'true');
    expect(await calls(page)).toContainEqual({ cmd: 'speakers_set_detect_on_save', args: { on: true } });
    await page.locator('#setting-speaker-model').scrollIntoViewIfNeeded();
    // The switch's knob has finished sliding
    await page.waitForTimeout(400);
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae6-speakers-settings-${scheme}.png` });
  });
}

test('the settings search finds speaker detection', async ({ page }) => {
  await open(page);
  await page.goto('/settings/');
  await page.getByRole('searchbox', { name: 'Search settings' }).fill('speakers');
  await expect(page.getByText('Detect speakers when a recording ends').first()).toBeVisible();
});

test('a detection already going when the dialog opens can be closed, and is seen to end', async ({ page }) => {
  await open(page, { installed: true, goingFor: 3 });
  const dialog = await openDialog(page, POND);
  await expect(dialog.getByRole('button', { name: 'Stop' })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(dialog).toHaveCount(0);
  await page.getByRole('button', { name: 'More for this meeting' }).click();
  await page.getByRole('menuitem', { name: 'Detect speakers' }).click();
  await expect(dialog.getByRole('button', { name: 'Close' })).toBeVisible();
  // It ended (or failed) without a word: the choices come back
  await expect(dialog.getByLabel('How many people spoke?')).toBeVisible();
  await expect(dialog.getByRole('button', { name: 'Stop' })).toHaveCount(0);
});

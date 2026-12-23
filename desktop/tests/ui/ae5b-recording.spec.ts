import { expect, test, type Page } from '@playwright/test';
import { mockCore } from './mock-core';
import { mockMore, moreCalls } from './mock-ae5b';

// Plan AE5b, recording choices: Record my thoughts, Transcript only, the language, the recording
// reminder, My notes beside the live transcript with Ask under them, and Add to note.

const SHOTS = process.env.SHOTS_DIR;
const POND = 'meeting-pond-committee';

const recCalls = (page: Page) => page.evaluate(() => (window as unknown as { __rec: { calls: { cmd: string; args: Record<string, unknown> }[] } }).__rec.calls);
const settingsCalls = (page: Page) => page.evaluate(() => (window as unknown as { __settings: { calls: { cmd: string; args: Record<string, unknown> }[] } }).__settings.calls);

for (const scheme of ['light', 'dark'] as const) {
  test(`Home's choices, the reminder and notes beside the live transcript (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await mockCore(page);
    await mockMore(page);
    await page.goto('/');
    await expect(page.getByRole('button', { name: 'Record my thoughts' })).toBeVisible();
    await page.getByRole('button', { name: 'Recording choices' }).click();
    await expect(page.getByRole('link', { name: 'More recording options' })).toHaveAttribute('href', '/settings/?section=recording');
    const only = page.getByLabel('Transcript only: do not save audio');
    await expect(only).not.toBeChecked();
    await only.check();
    await expect(page.getByText('Transcript only saves no audio file.')).toBeVisible();
    expect(await moreCalls(page)).toContainEqual({ cmd: 'recording_set_transcript_only', args: { on: true } });
    // Parakeet (the chosen model) finds the language itself; Japanese is not one of its languages
    await page.getByLabel('Language').selectOption('ja');
    await expect(page.getByText('does not know Japanese')).toBeVisible();
    await page.getByLabel('Language').selectOption('de');
    await expect(page.getByText('Parakeet finds the language by itself')).toBeVisible();
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae5b-home-${scheme}.png` });

    await page.getByRole('button', { name: 'Record', exact: true }).click();
    await expect(page).toHaveURL(/\/record\/$/);
    const start = (await recCalls(page)).find((c) => c.cmd === 'recording_start')!;
    // Parakeet is never told a language
    expect(start.args.options).toEqual({ language: null, transcript_only: true, kind: null });
    await expect(page.getByText('Transcript only: no audio is kept.')).toBeVisible();

    // The reminder: a card that does not stop anything
    const card = page.getByRole('complementary', { name: 'Tell people you are recording' });
    await expect(card).toBeVisible();
    await expect(page.getByRole('button', { name: 'Pause' })).toBeEnabled();
    // My notes and Ask beside the live transcript
    const notes = page.getByRole('complementary', { name: 'My notes and Ask' });
    await notes.getByLabel('My notes').fill('Benches first\n- ask Sam about the quote');
    await expect(notes.getByText('Saved')).toBeVisible();
    const saved = (await moreCalls(page)).filter((c) => c.cmd === 'notes_save').pop()!;
    expect(saved.args).toMatchObject({ meetingId: 'meeting-recording-test', text: 'Benches first\n- ask Sam about the quote' });
    await expect(notes.getByRole('button', { name: 'Ask about this meeting' })).toBeVisible();
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae5b-recording-${scheme}.png` });

    await card.getByLabel('Never show this again').check();
    await card.getByRole('button', { name: 'Got it' }).click();
    await expect(card).toHaveCount(0);
    expect(await settingsCalls(page)).toContainEqual({ cmd: 'set_reminder_on', args: { on: false } });

    // Notes can be hidden and shown again
    await notes.getByRole('button', { name: 'Hide notes' }).click();
    await page.getByRole('button', { name: 'Show my notes' }).click();
    await expect(page.getByRole('complementary', { name: 'My notes and Ask' }).getByLabel('My notes')).toHaveValue('Benches first\n- ask Sam about the quote');
  });
}

test('Record my thoughts starts a thoughts recording with no reminder', async ({ page }) => {
  await mockCore(page);
  await mockMore(page);
  await page.goto('/');
  await page.getByRole('button', { name: 'Record my thoughts' }).click();
  await expect(page).toHaveURL(/\/record\/$/);
  const start = (await recCalls(page)).find((c) => c.cmd === 'recording_start')!;
  expect(start.args.options).toEqual({ language: null, transcript_only: false, kind: 'thoughts' });
  await expect(page.getByRole('heading', { name: 'Recording', exact: true })).toBeVisible();
  await page.waitForTimeout(300);
  await expect(page.getByRole('complementary', { name: 'Tell people you are recording' })).toHaveCount(0);
});

test('Read more opens the guidance, with lines to copy', async ({ page }) => {
  await mockCore(page);
  await mockMore(page);
  await page.goto('/');
  await page.getByRole('button', { name: 'Record', exact: true }).click();
  await page.getByRole('complementary', { name: 'Tell people you are recording' }).getByRole('link', { name: 'Read more' }).click();
  await expect(page.getByRole('heading', { name: 'Telling people you are recording' })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Words you can use' })).toBeVisible();
  // Recording goes on meanwhile
  expect((await recCalls(page)).some((c) => c.cmd === 'recording_stop')).toBe(false);
});

for (const scheme of ['light', 'dark'] as const) {
  test(`My notes are edited on a saved meeting, and an answer is added to them (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await mockCore(page);
    await mockMore(page);
    await page.goto(`/meeting/?id=${POND}`);
    const notes = page.getByRole('textbox', { name: 'My notes' });
    await expect(notes).toHaveValue(/Benches: look for sturdy/);
    await notes.click();
    await notes.evaluate((el: HTMLTextAreaElement) => el.setSelectionRange(el.value.length, el.value.length));
    await notes.pressSequentially('\n- Kim: plant sale');
    await expect(page.getByText('Saved')).toBeVisible();

    await page.getByRole('button', { name: 'Ask about this meeting' }).click();
    const box = page.getByRole('region', { name: 'Ask about this meeting' });
    await box.getByLabel('Ask about this meeting').fill('Who is fixing the tap?');
    await box.getByRole('button', { name: 'Ask', exact: true }).click();
    const asked = await page.evaluate(() => (window as unknown as { __ask: { calls: { askId: string }[] } }).__ask.calls[0]);
    await page.evaluate((id) => (window as unknown as { __ask: { emit: (e: unknown) => void } }).__ask.emit({ ask_id: id, state: 'done', text: 'Priya is arranging the tap repair.' }), asked.askId);
    await box.getByRole('button', { name: 'Add to note' }).click();
    await expect(box.getByText('Added to My notes, marked as written by AI.')).toBeVisible();
    await expect(notes).toHaveValue(/- Kim: plant sale\n\n\*\*Ask \(AI generated\):\*\* Who is fixing the tap\?\n\nPriya is arranging the tap repair\.$/);
    // The editor saved what was typed before the answer went in
    const order = (await moreCalls(page)).filter((c) => c.cmd === 'notes_save' || c.cmd === 'notes_add_answer').map((c) => c.cmd);
    expect(order.slice(-2)).toEqual(['notes_save', 'notes_add_answer']);
    await notes.scrollIntoViewIfNeeded();
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae5b-notes-${scheme}.png` });
  });
}

test('notes with a picture are shown, not edited', async ({ page }) => {
  await mockCore(page);
  await mockMore(page, { notes: { [POND]: { markdown: 'Heron by the reeds\n\n[image]', editable: false, reason: 'These notes hold a picture, which this app cannot edit yet. They are shown as they are.' } } });
  await page.goto(`/meeting/?id=${POND}`);
  await expect(page.getByText('These notes hold a picture')).toBeVisible();
  await expect(page.getByRole('textbox', { name: 'My notes' })).toHaveCount(0);
});

test('typing before quitting is saved first, then the quit goes on', async ({ page }) => {
  await mockCore(page);
  await mockMore(page);
  await page.goto(`/meeting/?id=${POND}`);
  const notes = page.getByRole('textbox', { name: 'My notes' });
  await expect(notes).toHaveValue(/Benches: look for sturdy/);
  await notes.click();
  await notes.evaluate((el: HTMLTextAreaElement) => el.setSelectionRange(el.value.length, el.value.length));
  await notes.pressSequentially('\nGate');
  await expect.poll(async () => (await moreCalls(page)).filter((c) => c.cmd === 'notes_pending').at(-1)?.args.pending).toBe(true);
  // The core asks before quitting, before the editor's own wait is up
  await page.evaluate(() => (window as unknown as { __ae5b: { emit: (e: string, p: unknown) => void } }).__ae5b.emit('notes-flush', null));
  await expect.poll(async () => (await moreCalls(page)).map((c) => c.cmd).filter((c) => c === 'notes_save' || c === 'notes_flushed')).toEqual(['notes_save', 'notes_flushed']);
  const saved = (await moreCalls(page)).find((c) => c.cmd === 'notes_save');
  expect(String(saved?.args.text)).toMatch(/\nGate$/);
});

test('a bookmark added while typing is never overwritten', async ({ page }) => {
  await mockCore(page);
  await mockMore(page, { notes: { [POND]: { markdown: 'Agenda' } } });
  await page.goto(`/meeting/?id=${POND}`);
  const notes = page.getByRole('textbox', { name: 'My notes' });
  await expect(notes).toHaveValue('Agenda');
  // A bookmark arrives in the library meanwhile
  await page.evaluate((id) => {
    const n = (window as unknown as { __ae5b: { notes: Map<string, { markdown: string }> } }).__ae5b.notes.get(id)!;
    n.markdown = 'Agenda\n- Bookmark at 1:05';
  }, POND);
  await notes.click();
  await notes.evaluate((el: HTMLTextAreaElement) => el.setSelectionRange(el.value.length, el.value.length));
  await notes.pressSequentially('\nBenches');
  await expect(notes).toHaveValue('Agenda\nBenches\n- Bookmark at 1:05');
  await notes.evaluate((el: HTMLTextAreaElement) => el.setSelectionRange(el.value.indexOf('Benches') + 7, el.value.indexOf('Benches') + 7));
  await notes.pressSequentially(' first');
  await expect(notes).toHaveValue('Agenda\nBenches first\n- Bookmark at 1:05');
  await expect.poll(async () => page.evaluate((id) => (window as unknown as { __ae5b: { notes: Map<string, { markdown: string }> } }).__ae5b.notes.get(id)!.markdown, POND)).toBe('Agenda\nBenches first\n- Bookmark at 1:05');
});

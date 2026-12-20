import { expect, test, type Page } from '@playwright/test';
import { mockCore } from './mock-core';
import { mockMore, moreCalls } from './mock-ae5b';

// Plan AE5b, importing audio: the chooser on Home, a file dropped on the window, the slip that
// shows how it goes with Stop, and Transcribe again from a meeting's More menu.

const SHOTS = process.env.SHOTS_DIR;
const POND = 'meeting-pond-committee';

const send = (page: Page, event: string, payload: unknown) =>
  page.evaluate(([event, payload]) => (window as unknown as { __ae5b: { emit: (e: string, p: unknown) => void } }).__ae5b.emit(event as string, payload), [event, payload] as const);

for (const scheme of ['light', 'dark'] as const) {
  test(`imports a chosen file, shows how it goes, and opens the new meeting (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await mockCore(page);
    await mockMore(page);
    await page.goto('/?folder=folder-garden-club');
    await page.getByRole('button', { name: 'Import a recording' }).click();
    await expect.poll(async () => (await moreCalls(page)).find((c) => c.cmd === 'import_file')?.args).toEqual({
      path: '/fictional/Recordings/Heron call.m4a',
      folderId: 'folder-garden-club',
      options: { language: null, transcript_only: false, kind: null },
    });
    await send(page, 'import', { state: 'reading', job: 'job-1', title: 'Heron call' });
    const slip = page.getByRole('complementary', { name: 'Import' });
    await expect(slip).toContainText('Reading Heron call');
    await send(page, 'import', { state: 'transcribing', job: 'job-1', title: 'Heron call', done: 0.42 });
    await expect(slip).toContainText('Transcribing Heron call: 42%');
    await expect(slip.getByRole('button', { name: 'Stop' })).toBeVisible();
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae5b-import-${scheme}.png` });

    await page.evaluate(() => (window as unknown as { __ae5b: { addMeeting: (id: string, t: string, like: string) => void } }).__ae5b.addMeeting('meeting-heron-call', 'Heron call', 'meeting-heron'));
    await send(page, 'import', { state: 'done', job: 'job-1', title: 'Heron call', meeting_id: 'meeting-heron-call', lines: 4 });
    await expect(slip).toContainText('Heron call is ready.');
    // The list takes in the new meeting
    await expect(page.getByRole('navigation').getByText('Heron call', { exact: true })).toBeVisible();
    await slip.getByRole('link', { name: 'Open it' }).click();
    await expect(page).toHaveURL(/id=meeting-heron-call/);
    await expect(page.getByRole('heading', { name: 'Heron call', level: 1 })).toBeVisible();
    await expect(slip).toHaveCount(0);
  });
}

test('Stop ends an import, and nothing is kept', async ({ page }) => {
  await mockCore(page);
  await mockMore(page);
  await page.goto('/');
  await page.getByRole('button', { name: 'Import a recording' }).click();
  await send(page, 'import', { state: 'transcribing', job: 'job-1', title: 'Heron call', done: 0.1 });
  const slip = page.getByRole('complementary', { name: 'Import' });
  await slip.getByRole('button', { name: 'Stop' }).click();
  await expect.poll(async () => (await moreCalls(page)).some((c) => c.cmd === 'import_cancel')).toBe(true);
  await send(page, 'import', { state: 'cancelled', job: 'job-1', title: 'Heron call' });
  await expect(slip).toContainText('Import stopped. Nothing was kept.');
  await slip.getByRole('button', { name: 'Close' }).click();
  await expect(slip).toHaveCount(0);
});

test('a closed chooser imports nothing', async ({ page }) => {
  await mockCore(page);
  await mockMore(page);
  await page.goto('/');
  await page.evaluate(() => ((window as unknown as { __ae5b: { pick: string | null } }).__ae5b.pick = null));
  await page.getByRole('button', { name: 'Import a recording' }).click();
  await page.waitForTimeout(300);
  expect((await moreCalls(page)).filter((c) => c.cmd === 'import_file')).toHaveLength(0);
});

test('a file dropped on the window is imported into the folder shown', async ({ page }) => {
  await mockCore(page);
  await mockMore(page);
  await page.goto('/');
  await page.getByRole('navigation').getByText('Pond Watch').click();
  await send(page, 'tauri://drag-enter', { paths: ['/fictional/Pond dawn chorus.wav'] });
  await expect(page.getByText('Drop to import this recording')).toBeVisible();
  await send(page, 'tauri://drag-drop', { paths: ['/fictional/notes.txt', '/fictional/Pond dawn chorus.wav'] });
  await expect(page.getByText('Drop to import this recording')).toHaveCount(0);
  await expect.poll(async () => (await moreCalls(page)).find((c) => c.cmd === 'import_file')?.args.path).toBe('/fictional/Pond dawn chorus.wav');
  expect((await moreCalls(page)).find((c) => c.cmd === 'import_file')?.args.folderId).toBe('folder-pond-watch');

  await send(page, 'tauri://drag-drop', { paths: ['/fictional/notes.txt'] });
  await expect(page.getByRole('complementary', { name: 'Import' })).toContainText('Only audio files can be imported');
});

test('Transcribe again starts from the More menu, or says why it cannot', async ({ page }) => {
  await mockCore(page);
  await mockMore(page, { againRefused: { 'meeting-heron': 'This meeting was recorded as transcript only, so no audio was saved.' } });
  await page.goto(`/meeting/?id=${POND}`);
  await page.getByRole('button', { name: 'More for this meeting' }).click();
  await page.getByRole('menuitem', { name: 'Transcribe again' }).click();
  await expect.poll(async () => (await moreCalls(page)).find((c) => c.cmd === 'import_again')?.args.meetingId).toBe(POND);
  await send(page, 'import', { state: 'transcribing', job: 'job-2', title: 'Pond committee (transcribed again)', done: 0.05 });
  await expect(page.getByRole('complementary', { name: 'Import' })).toContainText('Transcribing Pond committee (transcribed again): 5%');

  await page.goto('/meeting/?id=meeting-heron');
  await page.getByRole('button', { name: 'More for this meeting' }).click();
  await page.getByRole('menuitem', { name: 'Transcribe again' }).click();
  await expect(page.getByRole('complementary', { name: 'Import' })).toContainText('recorded as transcript only');
});

test('files dropped together are imported one after another, and a stop stops the rest', async ({ page }) => {
  await mockCore(page);
  await mockMore(page);
  await page.goto('/');
  const files = ['/fictional/Heron call.m4a', '/fictional/Pond dawn chorus.wav', '/fictional/Bench repair.mp3'];
  // Sent again until the window listens (it starts listening once the page has loaded)
  await expect(async () => {
    await send(page, 'tauri://drag-enter', { paths: files });
    await expect(page.getByText('Drop to import this recording')).toBeVisible({ timeout: 500 });
  }).toPass();
  await send(page, 'tauri://drag-drop', { paths: files });
  const started = async () => (await moreCalls(page)).filter((c) => c.cmd === 'import_file').map((c) => c.args.path);
  await expect.poll(started).toEqual([files[0]]);
  await send(page, 'import', { state: 'transcribing', job: 'job-1', title: 'Heron call', done: 0.5 });
  const slip = page.getByRole('complementary', { name: 'Import' });
  await expect(slip).toContainText('(1 of 3)');
  await send(page, 'import', { state: 'done', job: 'job-1', title: 'Heron call', meeting_id: 'meeting-heron', lines: 3 });
  await expect.poll(started).toEqual([files[0], files[1]]);
  await send(page, 'import', { state: 'transcribing', job: 'job-2', title: 'Pond dawn chorus', done: 0.1 });
  await expect(slip).toContainText('(2 of 3)');
  await slip.getByRole('button', { name: 'Stop' }).click();
  await expect(slip).toContainText('Stopping');
  await send(page, 'import', { state: 'cancelled', job: 'job-2', title: 'Pond dawn chorus' });
  await expect(slip).toContainText('Import stopped. Nothing was kept.');
  await page.waitForTimeout(300);
  expect(await started()).toHaveLength(2);
});

test('recording waits for an import, and quitting during one asks first', async ({ page }) => {
  await mockCore(page);
  await mockMore(page);
  await page.goto('/');
  await send(page, 'import', { state: 'transcribing', job: 'job-1', title: 'Heron call', done: 0.3 });
  await expect(page.getByText('An import is running: stop it to record.')).toBeVisible();
  await page.getByRole('button', { name: 'Stop import' }).click();
  await expect.poll(async () => (await moreCalls(page)).some((c) => c.cmd === 'import_cancel')).toBe(true);

  await send(page, 'import', { state: 'quit_asked' });
  const ask = page.getByRole('alertdialog', { name: 'Quit during an import' });
  await expect(ask).toContainText('Stop it and quit?');
  await ask.getByRole('button', { name: 'Keep importing' }).click();
  await expect(ask).toHaveCount(0);
  await send(page, 'import', { state: 'quit_asked' });
  await page.getByRole('button', { name: 'Stop and quit' }).click();
  await expect.poll(async () => (await moreCalls(page)).some((c) => c.cmd === 'import_stop_and_quit')).toBe(true);
  await send(page, 'import', { state: 'cancelled', job: 'job-1', title: 'Heron call' });
  await expect(page.getByText('An import is running: stop it to record.')).toHaveCount(0);
});

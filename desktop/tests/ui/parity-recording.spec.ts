import { expect, test, type Page } from '@playwright/test';
import { mockCore } from './mock-core';
import { mockMore, moreCalls, copied, type MoreOptions } from './mock-ae5b';
import { mockConnections } from './mock-connections';
import { mockRecording, parityCalls, PIXEL, type RecordingMock } from './mock-recording';

// Parity: Home, the recording screen, pictures in notes, and the recording and storage settings.

const SHOTS = process.env.SHOTS_DIR;
const POND = 'meeting-pond-committee';

type Call = { cmd: string; args: Record<string, unknown> };
const recCalls = (page: Page) => page.evaluate(() => (window as unknown as { __rec: { calls: Call[] } }).__rec.calls);
const emit = (page: Page, event: Record<string, unknown>) => page.evaluate((e) => (window as unknown as { __rec: { emit: (e: unknown) => void } }).__rec.emit(e), event);
const send = (page: Page, event: string, payload: unknown) =>
  page.evaluate(([e, p]) => (window as unknown as { __ae5b: { emit: (e: string, p: unknown) => void } }).__ae5b.emit(e as string, p), [event, payload] as const);

// A made-up drawing, large enough to look at
const DRAWN = `data:image/svg+xml,${encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="640" height="400"><rect width="640" height="400" fill="#a9b99a"/><ellipse cx="320" cy="290" rx="260" ry="70" fill="#6f93a5"/><circle cx="480" cy="90" r="40" fill="#e0a080"/></svg>')}`;

async function open(page: Page, path: string, mock: RecordingMock = {}, more: MoreOptions = {}) {
  await mockCore(page);
  await mockMore(page, more);
  await mockRecording(page, mock);
  await page.goto(path);
}

async function recording(page: Page, mock: RecordingMock = {}) {
  await open(page, '/', mock);
  await page.getByRole('button', { name: 'Record', exact: true }).click();
  await expect(page).toHaveURL(/\/record\/$/);
  await emit(page, { kind: 'model', state: 'ready', message: null });
  await page.getByRole('complementary', { name: 'Tell people you are recording' }).getByRole('button', { name: 'Got it' }).click();
}

const line = (n: number) => ({
  kind: 'line',
  line: { id: `line-${n}`, text: `Bench ${n} by the pond needs paint, and the gate beside it a new hinge.`, start: n * 4, end: n * 4 + 3, side: null },
});

// ===== Home =====

test('Home records more onto the latest recording', async ({ page }) => {
  await open(page, '/', { latest: { id: POND, title: 'Pond committee' } });
  await page.getByRole('button', { name: 'Record more onto Pond committee' }).click();
  await expect(page).toHaveURL(/\/record\/$/);
  const start = (await recCalls(page)).find((c) => c.cmd === 'recording_start')!;
  expect(start.args.options).toEqual({ language: null, continues: POND });
});

test('Home offers nothing to continue when there is no recording', async ({ page }) => {
  await open(page, '/');
  await expect(page.getByText('Tap the leaf to record')).toBeVisible();
  await expect(page.getByRole('button', { name: /Record more onto/ })).toHaveCount(0);
});

test('a library in iCloud Drive is offered with what joining does, and joined on a yes', async ({ page }) => {
  await mockCore(page);
  await mockMore(page);
  await mockConnections(page);
  await page.goto('/');
  const offer = page.getByRole('region', { name: 'Your library in iCloud Drive' });
  await expect(offer).toContainText('adds 4 meetings to this computer, shares 6 meetings from it and makes 1 folder with the same name into one');
  const asked = () => page.evaluate(() => (window as unknown as { __connections: { calls: Call[] } }).__connections.calls.filter((c) => c.cmd === 'sync_turn_on'));
  expect(await asked()).toEqual([]);
  await offer.getByRole('button', { name: 'Join this library' }).click();
  await expect(page.getByText('Joined. The meetings from your other devices')).toBeVisible();
  expect((await asked())[0].args).toMatchObject({ folder: '/made/up/iCloud Drive/Chatterleaf', startNew: false });
});

test('a Mac on another folder is offered the library the iPhone moved to iCloud', async ({ page }) => {
  await mockCore(page);
  await mockMore(page);
  await mockConnections(page, { syncOn: true, phoneInICloud: true });
  await page.goto('/');
  const offer = page.getByRole('region', { name: 'Your library in iCloud Drive' });
  await expect(offer).toContainText('Your iPhone or iPad now syncs with iCloud, and this computer still uses another folder.');
  await expect(offer).toContainText('the folder used until now stays as it is');
  if (process.env.SHOTS_DIR) await page.screenshot({ path: `${process.env.SHOTS_DIR}/desktop-icloud-home.png` });
  await offer.getByRole('button', { name: 'Join this library' }).click();
  await expect(page.getByText('Joined. The meetings from your other devices')).toBeVisible();
});

test('"Not now" is remembered', async ({ page }) => {
  await mockCore(page);
  await mockMore(page);
  await mockConnections(page);
  await page.goto('/');
  const offer = page.getByRole('region', { name: 'Your library in iCloud Drive' });
  await offer.getByRole('button', { name: 'Not now' }).click();
  await expect(offer).toHaveCount(0);
  await page.reload();
  await expect(page.getByText('Tap the leaf to record')).toBeVisible();
  await page.waitForTimeout(500);
  await expect(offer).toHaveCount(0);
});

test('a folder that is no library yet is not offered', async ({ page }) => {
  await mockCore(page);
  await mockMore(page);
  await mockConnections(page, { notLibrary: true });
  await page.goto('/');
  await expect(page.getByText('Tap the leaf to record')).toBeVisible();
  await page.waitForTimeout(500);
  await expect(page.getByRole('region', { name: 'Your library in iCloud Drive' })).toHaveCount(0);
});

// ===== The recording screen =====

test('the transcript can be hidden and shown, and one of the two is always there', async ({ page }) => {
  await recording(page);
  const transcript = page.getByRole('region', { name: 'Live transcript' });
  const notes = page.getByRole('complementary', { name: 'My notes and Ask' });
  const before = (await notes.boundingBox())!.width;
  await notes.getByLabel('My notes', { exact: true }).fill('Benches first');
  await page.getByRole('button', { name: 'Hide transcript' }).click();
  await expect(transcript).toHaveCount(0);
  await expect(page.getByRole('separator', { name: 'Width of the live transcript' })).toHaveCount(0);
  expect((await notes.boundingBox())!.width).toBeGreaterThan(before);
  await expect(notes.getByLabel('My notes', { exact: true })).toHaveValue('Benches first');
  // Words said meanwhile are there when it is shown again
  await emit(page, line(1));
  await page.getByRole('button', { name: 'Show the transcript' }).click();
  await expect(transcript).toContainText('Bench 1 by the pond');
  await page.getByRole('button', { name: 'Hide transcript' }).click();
  await notes.getByRole('button', { name: 'Hide notes' }).click();
  await expect(notes).toHaveCount(0);
  await expect(transcript).toBeVisible();
});

test('a Whisper model is told another language while recording', async ({ page }) => {
  await recording(page, { whisper: true });
  await page.getByRole('region', { name: 'Live transcript' }).getByLabel('Language').selectOption('ja');
  await expect.poll(() => parityCalls(page)).toContainEqual({ cmd: 'recording_set_language', args: { language: 'ja' } });
  await page.getByLabel('Language').selectOption('auto');
  await expect.poll(() => parityCalls(page)).toContainEqual({ cmd: 'recording_set_language', args: { language: null } });
  // For this recording only: the choice for the next ones stays
  expect(await page.evaluate(() => localStorage.getItem('primaryLanguage'))).toBeNull();
});

test('Parakeet finds the language, so there is nothing to choose', async ({ page }) => {
  await recording(page);
  await expect(page.getByText('Language: found automatically')).toBeVisible();
  await expect(page.getByLabel('Language', { exact: true })).toHaveCount(0);
});

test('a recordings folder that is away does not stop the recording, and the page says where it goes', async ({ page }) => {
  const said = 'Your recordings folder is not available, so this recording is being saved in the app\u2019s own folder instead.';
  await recording(page, { startProblem: said });
  await expect(page.getByText(said)).toBeVisible();
  await expect(page.getByRole('button', { name: 'Stop' })).toBeEnabled();
});

test('someone on another page sees the saving, then the way to the meeting', async ({ page }) => {
  await recording(page, { slowStop: true });
  await page.getByRole('button', { name: 'Stop' }).click();
  await expect(page.getByText('Saving the recording', { exact: false })).toHaveCount(1);
  await page.getByRole('navigation').getByRole('link', { name: 'Home' }).click();
  await expect(page.getByRole('complementary', { name: 'Saving the recording' })).toBeVisible();
  // Home and the sidebar say the same, not that it still records
  await expect(page.getByRole('link', { name: 'Saving the recording. Open it' })).toBeVisible();
  await expect(page.getByRole('navigation').getByRole('link', { name: /^Saving/ })).toBeVisible();
  await expect(page.getByText('Recording now')).toHaveCount(0);
  await page.evaluate(() => (window as unknown as { __parity: { finishSaving: () => void } }).__parity.finishSaving());
  const slip = page.getByRole('complementary', { name: 'Recording saved' });
  await expect(slip).toContainText('The recording is saved.');
  await expect(page).not.toHaveURL(/meeting/);
  await expect(slip.getByRole('link', { name: 'View meeting' })).toHaveAttribute('href', /\/meeting\/\?id=meeting-recording-test/);
  await slip.getByRole('link', { name: 'View meeting' }).click();
  await expect(page).toHaveURL(/\/meeting\/\?id=meeting-recording-test/);
  await expect(slip).toHaveCount(0);
});

test('the recording screen opens the meeting itself, with no second note', async ({ page }) => {
  await recording(page);
  await page.getByRole('button', { name: 'Stop' }).click();
  await expect(page).toHaveURL(/\/meeting\//);
  await page.waitForTimeout(300);
  await expect(page.getByRole('complementary', { name: 'Recording saved' })).toHaveCount(0);
});

for (const size of [
  { width: 1180, height: 760 },
  { width: 900, height: 600 },
  { width: 720, height: 480 },
]) {
  test(`a growing transcript never overlaps the controls (${size.width}x${size.height})`, async ({ page }) => {
    await page.setViewportSize(size);
    await recording(page);
    const places = async () => {
      const box = async (l: ReturnType<Page['locator']>) => (await l.boundingBox())!;
      return { stop: await box(page.getByRole('button', { name: 'Stop' })), options: await box(page.locator('.rec-options')), transcript: await box(page.locator('.live-transcript')), notes: await box(page.locator('.rec-notes')) };
    };
    const before = await places();
    for (let n = 1; n <= 60; n++) await emit(page, line(n));
    await expect(page.getByText('Bench 60 by the pond')).toBeVisible();
    const after = await places();
    expect(after).toEqual(before);
    expect(after.stop.y + after.stop.height).toBeLessThanOrEqual(after.transcript.y);
    expect(after.options.y + after.options.height).toBeLessThanOrEqual(after.transcript.y);
    expect(after.transcript.x + after.transcript.width).toBeLessThanOrEqual(after.notes.x);
    // The lines scroll inside their own box, and what comes after it keeps clear of it
    const scrolls = await page.locator('.live-lines').evaluate((el) => ({ inside: el.scrollHeight > el.clientHeight, end: Math.abs(el.scrollHeight - el.clientHeight - el.scrollTop) < 3 }));
    expect(scrolls).toEqual({ inside: true, end: true });
    const below = (await page.getByRole('button', { name: /floating recorder/ }).boundingBox())!;
    expect(after.transcript.y + after.transcript.height).toBeLessThanOrEqual(below.y);
    // The Stop button is what is under its own middle
    await page.getByRole('button', { name: 'Stop' }).click({ trial: true });
    if (SHOTS && size.width === 720) await page.screenshot({ path: `${SHOTS}/parity-recording-small.png` });
  });
}

// ===== Pictures in notes =====

const png = { name: 'heron.png', mimeType: 'image/png', buffer: Buffer.from(PIXEL.split(',')[1], 'base64') };
const notesSaved = async (page: Page) => (await moreCalls(page)).filter((c) => c.cmd === 'notes_save').pop()?.args.text;

test('a picture is added to the notes, shown under them, and removed', async ({ page }) => {
  await open(page, `/meeting/?id=${POND}`, {}, { notes: { [POND]: { markdown: 'Heron at the pond\nLunch' } } });
  const notes = page.locator('[data-my-notes]');
  const area = notes.getByLabel('My notes', { exact: true });
  await area.click();
  await area.evaluate((el: HTMLTextAreaElement) => el.setSelectionRange(3, 3));
  await notes.getByLabel('Pictures for the notes').setInputFiles(png);
  await expect(area).toHaveValue('Heron at the pond\n[image pic1]\nLunch');
  await expect(notes.getByRole('img', { name: 'Picture in the notes, image pic1' })).toBeVisible();
  await expect.poll(() => notesSaved(page)).toBe('Heron at the pond\n[image pic1]\nLunch');
  await notes.getByRole('button', { name: 'Remove image pic1' }).click();
  await expect(notes.getByRole('img')).toHaveCount(0);
  await expect.poll(() => notesSaved(page)).toBe('Heron at the pond\nLunch');
});

test('a picture can be pasted, and other files are refused in words', async ({ page }) => {
  await open(page, `/meeting/?id=${POND}`, {}, { notes: { [POND]: { markdown: '' } } });
  const notes = page.locator('[data-my-notes]');
  const area = notes.getByLabel('My notes', { exact: true });
  await expect(area).toBeVisible();
  const paste = (type: string, size: number, text = '') =>
    area.evaluate(
      (el, a) => {
        const data = new DataTransfer();
        data.items.add(new File([new Uint8Array(a.size)], 'made-up', { type: a.type }));
        if (a.text) data.setData('text/plain', a.text);
        el.dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }));
      },
      { type, size, text },
    );
  await paste('application/pdf', 10);
  await expect(notes.getByRole('alert')).toContainText('Only PNG, JPEG, GIF and WebP');
  await paste('image/png', 20 * 1024 * 1024 + 1);
  await expect(notes.getByRole('alert')).toContainText('larger than 20 MB');
  await paste('image/png', 10, 'Words copied from a table');
  expect((await parityCalls(page)).filter((c) => c.cmd === 'notes_add_picture')).toEqual([]);
  await paste('image/webp', 10);
  await expect(area).toHaveValue('[image pic1]\n');
  await expect(notes.getByRole('alert')).toHaveCount(0);
});

test('pictures dropped on the window go into the open notes', async ({ page }) => {
  await open(page, `/meeting/?id=${POND}`, {}, { notes: { [POND]: { markdown: 'Heron' } } });
  const area = page.getByRole('textbox', { name: 'My notes' });
  await expect(area).toBeVisible();
  await expect(async () => {
    await send(page, 'tauri://drag-enter', { paths: ['/made/up/heron.png'] });
    await expect(page.getByText('Drop to add it to your notes')).toBeVisible({ timeout: 500 });
  }).toPass();
  await send(page, 'tauri://drag-drop', { paths: ['/made/up/heron.png', '/made/up/reeds.jpg'] });
  await expect(page.getByRole('img', { name: /Picture in the notes/ })).toHaveCount(2);
  await expect(area).toHaveValue(/\[image pic1\]\n\[image pic2\]/);
  expect((await parityCalls(page)).filter((c) => c.cmd === 'notes_add_picture_file').map((c) => c.args.path)).toEqual(['/made/up/heron.png', '/made/up/reeds.jpg']);
  await expect(page.getByRole('complementary', { name: 'Import' })).toHaveCount(0);
});

test('a dropped file the core refuses is said beside the notes', async ({ page }) => {
  await open(page, `/meeting/?id=${POND}`, { dropRefused: 'Only PNG, JPEG, GIF and WebP pictures can go into notes.' }, { notes: { [POND]: { markdown: 'Heron' } } });
  const notes = page.locator('[data-my-notes]');
  await expect(notes.getByLabel('My notes', { exact: true })).toBeVisible();
  await expect(async () => {
    await send(page, 'tauri://drag-drop', { paths: ['/made/up/heron.heic'] });
    await expect(notes.getByRole('alert')).toContainText('Only PNG', { timeout: 500 });
  }).toPass();
  await expect(notes.getByLabel('My notes', { exact: true })).toHaveValue('Heron');
});

test('a copy for another AI says [image] and never names a file', async ({ page }) => {
  await open(page, `/meeting/?id=${POND}`, { pictures: { '[image pic1]': PIXEL } }, { notes: { [POND]: { markdown: 'Heron\n[image pic1]' } } });
  await expect(page.getByRole('img', { name: /pic1/ })).toBeVisible();
  await page.getByRole('button', { name: 'More for this meeting' }).click();
  await page.getByRole('menuitem', { name: 'Copy everything for AI' }).click();
  await expect.poll(async () => (await copied(page)).length).toBe(1);
  const text = (await copied(page))[0];
  expect(text).toContain('Heron\n[image]');
  expect(text).not.toContain('pic1');
});

// ===== Settings =====

const DEVICES: RecordingMock = {
  outputs: [
    { name: 'Built-in speakers', default: true },
    { name: 'Garden headphones', default: false },
  ],
};

test('the output is chosen, and the sound check shows both levels until stopped', async ({ page }) => {
  await open(page, '/settings/?section=recording', DEVICES);
  const output = page.getByRole('combobox', { name: 'Which speakers or headphones' });
  await expect(output.locator('option').first()).toHaveText('The default (Built-in speakers)');
  await output.selectOption('Garden headphones');
  await expect.poll(() => parityCalls(page)).toContainEqual({ cmd: 'recording_set_output', args: { name: 'Garden headphones' } });
  await expect(output).toHaveValue('Garden headphones');
  await expect(page.getByRole('meter')).toHaveCount(0);
  await page.getByRole('button', { name: 'Listen' }).click();
  const mic = page.getByRole('meter', { name: 'Microphone' });
  await expect(async () => {
    await send(page, 'audio-levels', { microphone: 0.1, system: 0, ended: false });
    await expect(mic).toHaveAttribute('aria-valuenow', '67', { timeout: 500 });
  }).toPass();
  await expect(mic).toHaveAttribute('aria-valuetext', 'Good');
  await expect(page.getByRole('meter', { name: "The computer's sound" })).toHaveAttribute('aria-valuetext', 'Silent');
  // Another microphone: the check goes on with it
  await page.getByRole('combobox', { name: 'Microphone' }).selectOption('Built-in microphone');
  await expect.poll(async () => (await parityCalls(page)).filter((c) => c.cmd === 'levels_start').length).toBe(2);
  await page.getByRole('button', { name: 'Stop' }).click();
  await expect(page.getByRole('meter')).toHaveCount(0);
  expect((await parityCalls(page)).some((c) => c.cmd === 'levels_stop')).toBe(true);
});

test('a sound check that ends by itself, one refused, and one left behind', async ({ page }) => {
  await open(page, '/settings/?section=recording', DEVICES);
  await page.getByRole('button', { name: 'Listen' }).click();
  await expect(async () => {
    await send(page, 'audio-levels', { microphone: null, system: null, ended: true });
    await expect(page.getByRole('button', { name: 'Listen' })).toBeVisible({ timeout: 500 });
  }).toPass();
  await page.getByRole('button', { name: 'Listen' }).click();
  await expect(page.getByRole('meter')).toHaveCount(2);
  await page.getByRole('button', { name: /^Privacy/ }).click();
  await expect.poll(async () => (await parityCalls(page)).some((c) => c.cmd === 'levels_stop')).toBe(true);
});

test('a refused sound check says why', async ({ page }) => {
  await open(page, '/settings/?section=recording', { ...DEVICES, levelsRefused: 'The microphone could not be opened. Check that one is connected, or choose another.' });
  await page.getByRole('button', { name: 'Listen' }).click();
  await expect(page.getByText('The microphone could not be opened.')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Listen' })).toBeVisible();
});

test('a recordings folder that is away is said in Settings', async ({ page }) => {
  await open(page, '/settings/?section=recording', { folderMissing: true });
  await expect(page.getByText('This folder is not available now.')).toBeVisible();
});

const LISTS = {
  pending: [{ id: 'meeting-heron', title: 'Heron count', why: 'Its drive is not connected.' }],
  kept_by_rules: [{ id: POND, title: 'Pond committee', why: 'Another meeting uses the same folder.' }],
  past_but_kept: [{ id: 'meeting-lily-pads', title: 'Lily pad survey', why: 'Kept because recordings are now kept until you delete them.' }],
  unmanaged: [{ name: 'Seed swap 2026-11-02', bytes: 48_000_000 }],
};

test('Privacy says what deleting cannot do and how the two ways without audio differ', async ({ page }) => {
  await open(page, '/settings/?section=privacy');
  const setting = page.locator('#setting-retention');
  await expect(setting).toContainText('a backup, a synced folder\u2019s own history'.replace('\u2019', "'"));
  await expect(setting).toContainText('writes an audio file and deletes it afterwards; "Transcript only", under Recording, never writes one.');
  await expect(setting).not.toContainText('speakers cannot be detected afterwards');
  await setting.getByLabel('Only until the transcript is saved').check();
  await expect(setting).toContainText('speakers cannot be detected afterwards');
  await expect(page.locator('#setting-storage-lists')).toContainText('None. Every recording folder belongs to a meeting.');
});

test('the storage lists say what stays and why, and only look', async ({ page }) => {
  await open(page, '/settings/?section=privacy', { lists: LISTS });
  const lists = page.locator('#setting-storage-lists');
  await expect(lists).toContainText('Deletion pendingHeron count Its drive is not connected.');
  await expect(lists).toContainText('Pond committee Another meeting uses the same folder.');
  await expect(lists).toContainText('Lily pad survey Kept because');
  await expect(lists).toContainText('Seed swap 2026-11-02 48 MB');
  await expect(lists.getByRole('button')).toHaveCount(0);
  await expect(lists.getByRole('link', { name: 'Heron count' })).toHaveAttribute('href', /id=meeting-heron/);
});

test('the daily check is shown on Windows while audio is deleted, and removed with one click', async ({ page }) => {
  await open(page, '/settings/?section=privacy', { daily: { on: true } });
  await page.getByLabel('For 7 days').check();
  const daily = page.getByRole('switch', { name: 'Check once a day when closed' });
  await expect(daily).toBeChecked();
  await daily.click();
  await expect(daily).not.toBeChecked();
  expect(await parityCalls(page)).toContainEqual({ cmd: 'daily_check', args: { on: false } });
  await page.getByLabel('Until I delete them').check();
  await expect(daily).toHaveCount(0);
});

test('there is no daily check where the computer has none', async ({ page }) => {
  await open(page, '/settings/?section=privacy');
  await page.getByLabel('For 7 days').check();
  await expect(page.locator('#setting-storage-lists')).toContainText('None.');
  await expect(page.getByRole('switch', { name: 'Check once a day when closed' })).toHaveCount(0);
});

// ===== Pictures of each screen =====

for (const scheme of ['light', 'dark'] as const) {
  test(`pictures (${scheme})`, async ({ page }) => {
    test.skip(!SHOTS, 'pictures only');
    await page.emulateMedia({ colorScheme: scheme });
    await mockCore(page);
    await mockMore(page, { notes: { [POND]: { markdown: 'Heron at the pond\n[image pic1]\nLunch' } } });
    await mockConnections(page);
    await mockRecording(page, { ...DEVICES, whisper: true, latest: { id: POND, title: 'Pond committee' }, lists: LISTS, daily: { on: true }, folderMissing: true, slowStop: true, pictures: { '[image pic1]': DRAWN } });
    const shot = (name: string) => page.screenshot({ path: `${SHOTS}/parity-${name}-${scheme}.png` });
    await page.goto('/');
    await expect(page.getByRole('region', { name: 'Your library in iCloud Drive' })).toBeVisible();
    await shot('home');
    await page.setViewportSize({ width: 720, height: 480 });
    await shot('home-small');
    await page.setViewportSize({ width: 1180, height: 760 });
    await page.goto(`/meeting/?id=${POND}`);
    await expect(page.getByRole('img', { name: /pic1/ })).toBeVisible();
    await page.locator('[data-my-notes]').scrollIntoViewIfNeeded();
    await shot('notes');
    await page.goto('/settings/?section=recording');
    await page.getByRole('button', { name: 'Listen' }).click();
    await expect(async () => {
      await send(page, 'audio-levels', { microphone: 0.1, system: 0.01, ended: false });
      await expect(page.getByRole('meter', { name: 'Microphone' })).toHaveAttribute('aria-valuenow', '67', { timeout: 500 });
    }).toPass();
    await page.locator('#setting-sound-check').scrollIntoViewIfNeeded();
    await shot('sound-check');
    await page.locator('#setting-save-folder').scrollIntoViewIfNeeded();
    await shot('folder-away');
    await page.goto('/settings/?section=privacy');
    await page.getByLabel('Only until the transcript is saved').check();
    await expect(page.getByRole('switch', { name: 'Check once a day when closed' })).toBeVisible();
    await shot('retention');
    await page.locator('#setting-storage-lists').scrollIntoViewIfNeeded();
    await shot('storage');
    await page.goto('/');
    await page.getByRole('button', { name: 'Record', exact: true }).click();
    await expect(page).toHaveURL(/\/record\/$/);
    await page.getByRole('button', { name: 'Got it' }).click();
    await emit(page, { kind: 'model', state: 'ready', message: null });
    for (let n = 1; n < 6; n++) await emit(page, line(n));
    await expect(page.getByText('Bench 5 by the pond')).toBeVisible();
    await shot('recording');
    await page.getByRole('button', { name: 'Hide transcript' }).click();
    await shot('transcript-hidden');
    await page.getByRole('button', { name: 'Stop' }).click();
    await page.getByRole('navigation').getByRole('link', { name: 'Home' }).click();
    await expect(page.getByRole('complementary', { name: 'Saving the recording' })).toBeVisible();
    await shot('saving');
    await page.evaluate(() => (window as unknown as { __parity: { finishSaving: () => void } }).__parity.finishSaving());
    await expect(page.getByRole('link', { name: 'View meeting' })).toBeVisible();
    await shot('saved');
  });
}

import { expect, test, type Page } from '@playwright/test';
import { mockCore } from './mock-core';
import { mockMore } from './mock-ae5b';
import { mockAe6, type Ae6Options } from './mock-ae6';

// Meetings as a whole (plan AE6): New meeting opens My notes ready to type and records into the
// meeting later; an empty one goes away; each meeting's menu (right click, "...", the keyboard)
// renames in place and deletes after a yes; the sidebar's width; a sync's renames show at once.
// The saved meeting page: the split, hiding the transcript, paragraphs, continued parts, pages,
// the audio in words with Keep this one and Delete audio now, the recording folder, and a
// summary changed by hand.

const SHOTS = process.env.SHOTS_DIR;
const side = (page: Page) => page.getByRole('navigation', { name: 'Library' });
const row = (page: Page, title: string) => side(page).locator('.meeting-item').filter({ has: page.locator('.title', { hasText: title }) });
const calls = (page: Page) => page.evaluate(() => (window as unknown as { __ae6: { calls: { cmd: string; args: Record<string, unknown> }[] } }).__ae6.calls);
const transcript = (page: Page) => page.getByRole('region', { name: 'Transcript' });

async function open(page: Page, url: string, options: Ae6Options = {}, recorder: { live?: boolean } = {}) {
  await mockCore(page, { recorder });
  await mockMore(page);
  await mockAe6(page, options);
  await page.goto(url);
}

test('New meeting opens My notes ready to type, and records into the meeting later', async ({ page }) => {
  await open(page, '/');
  await side(page).getByRole('button', { name: 'New meeting', exact: true }).click();
  await expect(page).toHaveURL(/\/meeting\/\?id=meeting-new-1&new=1/);
  const made = (await calls(page)).find((c) => c.cmd === 'meeting_create')!;
  expect(made.args.title).toMatch(/^Meeting, \d{1,2} [A-Z][a-z]{2} \d{4} \d{2}:\d{2}$/);
  expect(made.args.folderId).toBeNull();
  await expect(page.getByRole('heading', { level: 3, name: 'No recording yet' })).toBeVisible();
  await expect(page.getByText('Your notes are enough. Recording is optional and joins this meeting.')).toBeVisible();
  const notes = page.getByRole('textbox', { name: 'My notes' });
  await expect(notes).toBeFocused();
  await page.keyboard.type('Bring the seed list.');
  await expect(notes).toHaveValue('Bring the seed list.');
  // No split, no transcript and no audio words on a meeting with notes only
  await expect(page.getByRole('separator', { name: 'Resize transcript and notes' })).toHaveCount(0);
  await expect(page.locator('.audio-status')).toHaveCount(0);
  // The list reads a default name as New meeting (parity, Rows)
  await expect(row(page, 'New meeting')).toHaveCount(1);
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae6-meetings-notes-first-light.png` });

  await page.getByRole('button', { name: 'Record', exact: true }).click();
  await expect(page).toHaveURL(/\/record\//);
  const started = await page.evaluate(() => (window as unknown as { __rec: { calls: { cmd: string; args: { options: { into?: string } } }[] } }).__rec.calls.find((c) => c.cmd === 'recording_start'));
  expect(started?.args.options.into).toBe('meeting-new-1');
});

test('Record is refused on a notes-first meeting while another recording runs', async ({ page }) => {
  await open(page, '/', {}, { live: true });
  await side(page).getByRole('button', { name: 'New meeting', exact: true }).click();
  const record = page.getByRole('button', { name: 'Record', exact: true });
  await expect(record).toBeDisabled();
  await expect(page.getByText('Another recording is in progress.')).toBeVisible();
});

test('an empty new meeting goes away when left; one with notes stays', async ({ page }) => {
  await open(page, '/');
  await side(page).getByRole('button', { name: 'New meeting', exact: true }).click();
  await expect(page.getByRole('textbox', { name: 'My notes' })).toBeFocused();
  const title = (await calls(page)).find((c) => c.cmd === 'meeting_create')!.args.title as string;
  await side(page).getByRole('link', { name: /^Pond committee/ }).click();
  await expect(page.getByRole('heading', { level: 1, name: 'Pond committee' })).toBeVisible();
  await expect.poll(async () => (await calls(page)).some((c) => c.cmd === 'meeting_discard_empty')).toBe(true);
  await expect(row(page, title)).toHaveCount(0);

  // With notes, it stays
  await side(page).getByRole('button', { name: 'New meeting', exact: true }).click();
  await expect(page).toHaveURL(/meeting-new-2/);
  await page.getByRole('textbox', { name: 'My notes' }).fill('Ask about the shed key.');
  await expect(page.getByText('Saved', { exact: true })).toBeVisible();
  await side(page).getByRole('link', { name: /^Pond committee/ }).click();
  await expect.poll(async () => (await calls(page)).filter((c) => c.cmd === 'meeting_discard_empty').length).toBe(2);
  await expect(side(page).locator('.meeting-item')).toHaveCount(6);
});

test('a new meeting whose notes could not be saved is never tidied away', async ({ page }) => {
  await open(page, '/');
  await side(page).getByRole('button', { name: 'New meeting', exact: true }).click();
  await expect(page.getByRole('textbox', { name: 'My notes' })).toBeFocused();
  // Saving fails from now on (a full disk, a busy library)
  await page.evaluate(() => {
    const w = window as unknown as { __TAURI_INTERNALS__: { invoke: (cmd: string, args: unknown) => Promise<unknown> } };
    const inner = w.__TAURI_INTERNALS__.invoke;
    w.__TAURI_INTERNALS__.invoke = async (cmd, args) => {
      if (cmd === 'notes_save') throw new Error('The library is busy.');
      return inner(cmd, args);
    };
  });
  await page.keyboard.type('Ask about the shed key.');
  await side(page).getByRole('link', { name: /^Pond committee/ }).click();
  await expect(page.getByRole('heading', { level: 1, name: 'Pond committee' })).toBeVisible();
  await page.waitForTimeout(2600);
  expect((await calls(page)).filter((c) => c.cmd === 'meeting_discard_empty')).toEqual([]);
  await expect(side(page).locator('.meeting-item')).toHaveCount(6);
});

test('a folder’s + makes a notes-first meeting filed there', async ({ page }) => {
  await open(page, '/');
  await side(page).locator('.folder-row').filter({ hasText: 'Neighbourhood' }).hover();
  await side(page).getByRole('button', { name: 'New meeting in Neighbourhood' }).click();
  await expect(page.getByRole('heading', { level: 3, name: 'No recording yet' })).toBeVisible();
  const made = (await calls(page)).find((c) => c.cmd === 'meeting_create')!;
  expect(made.args.folderId).toBe('folder-neighbourhood');
});

test('New meeting from Home', async ({ page }) => {
  await open(page, '/');
  await page.getByTestId('home').getByRole('button', { name: 'New meeting', exact: true }).click();
  await expect(page.getByRole('textbox', { name: 'My notes' })).toBeFocused();
});

test('a meeting’s menu: by right click, by "...", by the keyboard; rename in place', async ({ page }) => {
  await open(page, '/');
  const link = side(page).getByRole('link', { name: /^Pond committee/ });
  await link.click({ button: 'right' });
  const menu = side(page).getByRole('menu');
  await expect(menu.getByRole('menuitem')).toHaveText(['Rename', 'Copy everything for AI', 'Save as a Markdown file', 'Delete']);
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae6-meetings-row-menu-light.png` });
  await page.keyboard.press('Escape');
  await expect(menu).toHaveCount(0);
  // Right click did not open the meeting
  await expect(page).not.toHaveURL(/meeting\//);

  // The keyboard: Shift F10 on the focused row
  await link.focus();
  await page.keyboard.press('Shift+F10');
  await side(page).getByRole('menuitem', { name: 'Rename' }).click();
  const name = side(page).getByRole('textbox', { name: 'New name for Pond committee' });
  await expect(name).toHaveValue('Pond committee');
  await name.fill('   ');
  await name.press('Enter');
  await expect(side(page).getByRole('alert')).toHaveText('Type a name for the meeting.');
  await name.fill('Pond committee, autumn');
  await name.press('Enter');
  await expect(side(page).getByRole('link', { name: /^Pond committee, autumn/ })).toBeVisible();
  await expect(side(page).getByRole('status').first()).toHaveText('Renamed to \u201cPond committee, autumn\u201d.');

  // Escape leaves it as it was
  await row(page, 'Show prep').hover();
  await side(page).getByRole('button', { name: 'More for Show prep' }).click();
  await side(page).getByRole('menuitem', { name: 'Rename' }).click();
  await side(page).getByRole('textbox', { name: 'New name for Show prep' }).fill('Something else');
  await side(page).getByRole('textbox', { name: 'New name for Show prep' }).press('Escape');
  await expect(side(page).getByRole('link', { name: /^Show prep/ })).toBeFocused();
  expect((await calls(page)).filter((c) => c.cmd === 'meeting_rename').map((c) => c.args.title)).toEqual(['   ', 'Pond committee, autumn']);
});

test('deleting a meeting asks first, then removes it', async ({ page }) => {
  await open(page, '/meeting/?id=meeting-show-prep');
  await expect(page.getByRole('heading', { level: 1, name: 'Show prep' })).toBeVisible();
  await row(page, 'Show prep').hover();
  await side(page).getByRole('button', { name: 'More for Show prep' }).click();
  await side(page).getByRole('menuitem', { name: 'Delete' }).click();
  const ask = side(page).getByRole('group', { name: 'Delete Show prep?' });
  await expect(ask).toContainText('Its notes, transcript, summary and recording are removed from this computer. This cannot be undone.');
  await expect(ask.getByRole('button', { name: 'Keep it' })).toBeFocused();
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae6-meetings-delete-light.png` });
  await ask.getByRole('button', { name: 'Keep it' }).click();
  await expect(ask).toHaveCount(0);
  await expect(side(page).getByRole('link', { name: /^Show prep/ })).toBeFocused();
  // Escape closes the question too
  await row(page, 'Show prep').hover();
  await side(page).getByRole('button', { name: 'More for Show prep' }).click();
  await side(page).getByRole('menuitem', { name: 'Delete' }).click();
  await page.keyboard.press('Escape');
  await expect(side(page).getByRole('group', { name: 'Delete Show prep?' })).toHaveCount(0);
  await expect(side(page).getByRole('link', { name: /^Show prep/ })).toBeFocused();
  expect((await calls(page)).filter((c) => c.cmd === 'meeting_delete')).toEqual([]);

  await row(page, 'Show prep').hover();
  await side(page).getByRole('button', { name: 'More for Show prep' }).click();
  await side(page).getByRole('menuitem', { name: 'Delete' }).click();
  await side(page).getByRole('button', { name: 'Delete meeting' }).click();
  await expect(row(page, 'Show prep')).toHaveCount(0);
  await expect(side(page).getByRole('status').first()).toHaveText('Deleted \u201cShow prep\u201d: its notes, transcript, summary and recording.');
  // The keyboard moves on to the next meeting
  await expect(side(page).getByRole('link', { name: /^Heron sighting follow-up/ })).toBeFocused();
  // It was open: Home now
  await expect(page.getByTestId('home')).toBeVisible();
});

test('a meeting with a file in use is being deleted, and says so', async ({ page }) => {
  await open(page, '/', { deleteAnswer: 'waiting' });
  await row(page, 'Heron sighting follow-up').hover();
  await side(page).getByRole('button', { name: 'More for Heron sighting follow-up' }).click();
  await side(page).getByRole('menuitem', { name: 'Delete' }).click();
  await side(page).getByRole('button', { name: 'Delete meeting' }).click();
  await expect(side(page).getByRole('status').first()).toContainText('is being deleted. A recording file is in use');
  await expect(row(page, 'Heron sighting follow-up')).toHaveCount(0);
});

test('a meeting whose recording is outside the recordings folder is deleted, and says where the recording is', async ({ page }) => {
  await open(page, '/', { deleteAnswer: { kept: ['/Volumes/Made Up/Heron sighting follow-up'] } });
  await row(page, 'Heron sighting follow-up').hover();
  await side(page).getByRole('button', { name: 'More for Heron sighting follow-up' }).click();
  await side(page).getByRole('menuitem', { name: 'Delete' }).click();
  await side(page).getByRole('button', { name: 'Delete meeting' }).click();
  await expect(side(page).getByRole('status').first()).toContainText('outside your recordings folder, so it was left where it is: /Volumes/Made Up/Heron sighting follow-up');
  await expect(row(page, 'Heron sighting follow-up')).toHaveCount(0);
});

test('the sidebar’s width: dragged, by the keys, put back by a double click, remembered', async ({ page }) => {
  await open(page, '/');
  const edge = side(page).getByRole('separator', { name: 'Resize sidebar' });
  const width = () => side(page).evaluate((el) => Math.round(el.getBoundingClientRect().width));
  expect(await width()).toBe(236);
  await edge.focus();
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('ArrowRight');
  expect(await width()).toBe(268);
  await expect(edge).toHaveAttribute('aria-valuenow', '268');
  // Dragged
  const box = (await edge.boundingBox())!;
  await page.mouse.move(box.x + 4, box.y + 200);
  await page.mouse.down();
  await page.mouse.move(box.x + 84, box.y + 200, { steps: 5 });
  await page.mouse.up();
  expect(await width()).toBeGreaterThan(330);
  // A plain click changes nothing
  const now = await width();
  const b2 = (await edge.boundingBox())!;
  await page.mouse.click(b2.x + 4, b2.y + 300);
  expect(await width()).toBe(now);
  await page.reload();
  await expect(side(page)).toBeVisible();
  expect(await width()).toBe(now);
  await side(page).getByRole('separator', { name: 'Resize sidebar' }).dblclick();
  expect(await width()).toBe(236);
});

test('a sync’s renames show in the list at once', async ({ page }) => {
  await open(page, '/meeting/?id=meeting-lily-pads');
  await expect(page.getByRole('heading', { level: 1, name: 'Lily pad survey' })).toBeVisible();
  await page.evaluate(() => {
    const w = window as unknown as { __ae6: { renamed: Map<string, string> }; __ae5b: { emit: (e: string, p: unknown) => void } };
    w.__ae6.renamed.set('meeting-heron', 'Heron sighting, second visit');
    w.__ae5b.emit('vault-synced', { added: 0, updated: 1, removed: 0 });
  });
  await expect(side(page).getByRole('link', { name: /^Heron sighting, second visit/ })).toBeVisible();
});

test('the split moves by drag and keys, resets, and the transcript hides and comes back', async ({ page }) => {
  await open(page, '/meeting/?id=meeting-pond-committee');
  const bar = page.getByRole('separator', { name: 'Resize transcript and notes' });
  await expect(bar).toHaveAttribute('aria-valuenow', '48');
  await expect(bar).toHaveAttribute('title', 'Drag to resize. Double-click to reset.');
  const share = async () => {
    const t = (await transcript(page).boundingBox())!;
    const c = (await page.locator('.columns.split').boundingBox())!;
    return Math.round((t.width / c.width) * 100);
  };
  const first = await share();
  await bar.focus();
  await page.keyboard.press('ArrowLeft');
  await page.keyboard.press('ArrowLeft');
  await expect(bar).toHaveAttribute('aria-valuenow', '58');
  expect(await share()).toBeGreaterThan(first);
  await page.keyboard.press('End');
  await expect(bar).toHaveAttribute('aria-valuenow', '80');
  await page.keyboard.press('ArrowLeft');
  await expect(bar).toHaveAttribute('aria-valuenow', '80');
  await page.keyboard.press('Home');
  await expect(bar).toHaveAttribute('aria-valuenow', '20');
  const box = (await bar.boundingBox())!;
  await page.mouse.move(box.x + 6, box.y + 40);
  await page.mouse.down();
  await page.mouse.move(box.x - 200, box.y + 40, { steps: 6 });
  await page.mouse.up();
  const dragged = Number(await bar.getAttribute('aria-valuenow'));
  expect(dragged).toBeGreaterThan(20);
  await page.reload();
  await expect(page.getByRole('separator', { name: 'Resize transcript and notes' })).toHaveAttribute('aria-valuenow', String(dragged));
  await page.getByRole('separator', { name: 'Resize transcript and notes' }).dblclick();
  await expect(page.getByRole('separator', { name: 'Resize transcript and notes' })).toHaveAttribute('aria-valuenow', '48');

  await page.getByRole('button', { name: 'Hide transcript' }).click();
  await expect(transcript(page)).toHaveCount(0);
  await expect(page.getByRole('separator', { name: 'Resize transcript and notes' })).toHaveCount(0);
  await page.reload();
  await expect(page.getByRole('button', { name: 'Show transcript' })).toBeVisible();
  await expect(transcript(page)).toHaveCount(0);
  await page.getByRole('button', { name: 'Show transcript' }).click();
  await expect(transcript(page)).toBeVisible();
});

test('lines read as paragraphs, each line still editable, and a continued part has its divider', async ({ page }) => {
  await open(page, '/meeting/?id=meeting-pond-committee', {
    paragraphs: true,
    parts: { 'meeting-pond-committee': [{ part: 2, offset_s: 1265, started_at: '2026-11-12T15:05:00Z' }] },
  });
  const para = transcript(page).locator('#line-line-05');
  await expect(para).toContainText('could you arrange the repair?');
  await expect(para).toContainText('The pond looks well this month.');
  await expect(para).toContainText('The frogspawn is back, too.');
  await expect(para.locator('time')).toHaveText('15:03');
  await expect(para.locator('.who')).toHaveText('Sam');
  await expect(transcript(page).locator('ol.lines > li.line')).toHaveCount(11);
  // The second line keeps its own pencil
  await transcript(page).locator('#line-line-05b').hover();
  await transcript(page).getByRole('button', { name: 'Edit the line at 15:41' }).click();
  await expect(transcript(page).getByRole('textbox', { name: 'Edit line' })).toHaveValue('The pond looks well this month.');
  await transcript(page).getByRole('textbox', { name: 'Edit line' }).press('Escape');
  const divider = transcript(page).getByRole('separator');
  await expect(divider).toHaveText('Continued at 15:05');
  // Above the first line of the part
  const lines = await transcript(page).locator('ol.lines > li').evaluateAll((els) => els.map((e) => (e.getAttribute('role') === 'separator' ? 'divider' : e.id)));
  expect(lines.indexOf('divider')).toBe(lines.indexOf('line-line-08') - 1);
  for (const scheme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme: scheme });
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae6-meetings-page-${scheme}.png` });
  }
});

test('a bookmark in the notes stands beside the words it was made at', async ({ page }) => {
  await open(page, '/meeting/?id=meeting-pond-committee', { paragraphs: true, pondNotes: '- Ask about the frogs\n- Bookmark at 15:42' });
  // In the paragraph that begins at 15:03, and nowhere else
  await expect(transcript(page).locator('#line-line-05')).toContainText('Bookmark 15:42');
  await expect(transcript(page).locator('.bookmark-mark')).toHaveCount(1);
  // And on the timeline, where a click goes to those words
  await page.getByRole('region', { name: 'Who spoke when' }).getByRole('button', { name: 'Bookmark at 15:42' }).click();
  await expect(transcript(page).locator('.line[data-lit="true"]')).toContainText('Bookmark 15:42');
  for (const scheme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme: scheme });
    if (SHOTS) await transcript(page).locator('.bookmark-mark').scrollIntoViewIfNeeded();
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/bookmark-page-${scheme}.png` });
  }
});

test('a long transcript loads in pages, and a fast switch never mixes meetings', async ({ page }) => {
  await open(page, '/meeting/?id=meeting-long', { long: 2500, pageDelay: 300 });
  await expect(page.getByRole('heading', { level: 1, name: 'Long allotment meeting' })).toBeVisible();
  await expect(transcript(page).getByRole('status')).toContainText('more lines');
  await expect(transcript(page).locator('ol.lines > li')).toHaveCount(400);
  // Away before the first page lands
  await page.goto('/meeting/?id=meeting-pond-committee');
  await expect(page.getByRole('heading', { level: 1, name: 'Pond committee' })).toBeVisible();
  await page.waitForTimeout(700);
  await expect(transcript(page).locator('ol.lines > li')).toHaveCount(11);
  await expect(transcript(page)).not.toContainText('compost');

  await page.goto('/meeting/?id=meeting-long');
  await expect(transcript(page).locator('ol.lines > li')).toHaveCount(2500, { timeout: 15_000 });
  await expect(transcript(page).getByRole('status')).toHaveCount(0);
  // Each page after the last line read (the dev server runs each effect twice: counted once)
  const pages = new Set((await calls(page)).filter((c) => c.cmd === 'meeting_lines').map((c) => `${(c.args.after as { id: string }).id}+${c.args.limit}`));
  expect([...pages]).toEqual(['long-00399+1000', 'long-01399+1000', 'long-02399+1000']);
  const ids = await transcript(page).locator('ol.lines > li').evaluateAll((els) => els.map((e) => e.id));
  expect(new Set(ids).size).toBe(2500);
});

test('a link to a moment far into a long transcript reads the pages up to it and goes there', async ({ page }) => {
  // Line 1501 starts at 9000 s (2:30:00)
  await open(page, '/meeting/?id=meeting-long&t=9000', { long: 2500, pageDelay: 2500 });
  await expect(page.locator('.line[data-lit="true"]')).toContainText('Line 1501 about the compost bays.');
  // The line itself, not its highlight: that fades after 1.8 s, sometimes before the long scroll is checked
  await expect(page.locator('.line').filter({ hasText: 'Line 1501 about the compost bays.' })).toBeInViewport();
  // The last page is still on its way: the transcript says so, with a real ellipsis
  await expect(transcript(page).getByRole('status')).toHaveText('Loading 100 more lines\u2026');
});

test('a second link to a moment in the meeting already open goes there too', async ({ page }) => {
  await open(page, '/meeting/?id=meeting-pond-committee');
  const field = side(page).getByRole('searchbox', { name: 'Search meetings' });
  const results = side(page).getByRole('region', { name: 'Search results' });
  const lit = page.locator('.line[data-lit="true"]');
  await field.fill('seed swap');
  await results.getByRole('link').filter({ hasText: 'Pond committee' }).click();
  await expect(page).toHaveURL(/t=1211/);
  await expect(lit).toContainText('And the seed swap');
  await expect(lit).toBeInViewport();
  // Another moment in the same meeting, so the page stays as it is
  await field.fill('benches then');
  await results.getByRole('link').filter({ hasText: 'Pond committee' }).click();
  await expect(page).toHaveURL(/t=337/);
  await expect(lit).toContainText('go with two benches then');
  await expect(lit).toBeInViewport();
});

test('the audio in words, Keep this one, Delete audio now, and the recording folder', async ({ page }) => {
  await open(page, '/meeting/?id=meeting-pond-committee');
  const words = page.getByRole('button', { name: 'Audio options' });
  await expect(words).toHaveText('Audio kept until 8 Jan');
  await words.click();
  await page.getByRole('menuitem', { name: 'Keep this one' }).click();
  await expect(words).toHaveText('Audio kept');
  await expect(words).toBeFocused();
  await words.click();
  await expect(page.getByRole('menuitem', { name: 'Keep this one' })).toHaveCount(0);
  await page.getByRole('menuitem', { name: 'Delete audio now' }).click();
  const ask = page.getByRole('group', { name: 'Delete this recording\u2019s audio?' });
  await page.keyboard.press('Escape');
  await expect(ask).toHaveCount(0);
  await expect(words).toBeFocused();
  await words.click();
  await page.getByRole('menuitem', { name: 'Delete audio now' }).click();
  await expect(ask).toContainText('The audio file goes to the Bin. The transcript, notes and summary stay.');
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae6-meetings-audio-light.png` });
  await ask.getByRole('button', { name: 'Delete audio' }).click();
  await expect(page.locator('.audio-status')).toHaveText('Audio deleted on 20 Dec');
  await expect(page.getByRole('button', { name: 'Audio options' })).toHaveCount(0);

  await page.getByRole('button', { name: 'More for this meeting' }).click();
  await page.getByRole('menuitem', { name: 'Open recording folder' }).click();
  expect((await calls(page)).map((c) => c.cmd)).toEqual(['meeting_keep_audio', 'meeting_delete_audio', 'meeting_show_folder']);
});

test('the other audio words', async ({ page }) => {
  await open(page, '/meeting/?id=meeting-lily-pads', {
    audio: { 'meeting-lily-pads': { mode: 'transcript_only', state: 'none' }, 'meeting-heron': { expires_at: '2026-01-01T00:00:00Z' } },
  });
  await expect(page.locator('.audio-status')).toHaveText('No audio saved');
  await page.goto('/meeting/?id=meeting-heron');
  await expect(page.getByRole('button', { name: 'Audio options' })).toHaveText('Audio deletion pending');
});

test('a summary is changed by hand and saved', async ({ page }) => {
  await open(page, '/meeting/?id=meeting-pond-committee');
  const summary = page.getByRole('region', { name: 'Summary' });
  await summary.getByRole('button', { name: 'Edit' }).click();
  const box = page.getByRole('textbox', { name: 'Summary text' });
  await expect(box).toHaveValue(/A short meeting to agree next steps/);
  await box.fill('## Decisions\n\n- Two benches by the pond.');
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae6-meetings-summary-edit-light.png` });
  await page.getByRole('button', { name: 'Save summary' }).click();
  await expect(page.getByRole('region', { name: 'Summary' })).toContainText('Two benches by the pond.');
  await expect(page.getByRole('region', { name: 'Summary' })).not.toContainText('A short meeting to agree next steps');
  const saved = (await calls(page)).find((c) => c.cmd === 'summary_save');
  expect(saved?.args).toEqual({ meetingId: 'meeting-pond-committee', markdown: '## Decisions\n\n- Two benches by the pond.' });
});

for (const scheme of ['light', 'dark'] as const) {
  test(`the sidebar with New meeting and a row menu (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await open(page, '/meeting/?id=meeting-pond-committee');
    await expect(page.getByRole('heading', { level: 1, name: 'Pond committee' })).toBeVisible();
    await row(page, 'Show prep').hover();
    await side(page).getByRole('button', { name: 'More for Show prep' }).click();
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae6-meetings-sidebar-${scheme}.png` });
    await page.keyboard.press('Escape');
    await side(page).getByRole('button', { name: 'New meeting', exact: true }).click();
    await expect(page.getByRole('textbox', { name: 'My notes' })).toBeFocused();
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae6-meetings-notes-first-${scheme}.png` });
  });
}

test('a summary half changed is never thrown away by one key, and is there after a look elsewhere', async ({ page }) => {
  await open(page, '/meeting/?id=meeting-pond-committee');
  const edit = page.getByRole('region', { name: 'Summary' }).getByRole('button', { name: 'Edit' });
  const box = page.getByRole('textbox', { name: 'Summary text' });
  await edit.click();
  await page.keyboard.press('Escape');
  await expect(box).toHaveCount(0);
  await edit.click();
  await box.fill('Half a thought');
  await page.keyboard.press('Escape');
  await page.getByRole('button', { name: 'Keep editing' }).click();
  await expect(box).toHaveValue('Half a thought');
  await side(page).getByRole('link', { name: /^Heron/ }).first().click();
  await expect(box).toHaveCount(0);
  await side(page).getByRole('link', { name: /^Pond committee/ }).click();
  await expect(box).toHaveValue('Half a thought');
  // Closed and opened again
  await page.reload();
  await expect(box).toHaveValue('Half a thought');
  await box.press('Escape');
  await page.getByRole('button', { name: 'Discard changes' }).click();
  await expect(page.getByRole('region', { name: 'Summary' })).toContainText('A short meeting to agree next steps');
});

test('a rename in the sidebar shows on the open meeting', async ({ page }) => {
  await open(page, '/meeting/?id=meeting-pond-committee');
  await row(page, 'Pond committee').hover();
  await side(page).getByRole('button', { name: 'More for Pond committee' }).click();
  await side(page).getByRole('menuitem', { name: 'Rename' }).click();
  await page.keyboard.press('ControlOrMeta+a');
  await page.keyboard.type('Pond plans');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('heading', { level: 1, name: 'Pond plans' })).toBeVisible();
});

test('notes whose save failed are tried again, and come back after a look elsewhere', async ({ page }) => {
  await open(page, '/meeting/?id=meeting-heron');
  const notes = page.getByRole('textbox', { name: 'My notes' });
  await expect(notes).toBeVisible();
  await page.evaluate(() => {
    const w = window as unknown as { __busy: boolean; __TAURI_INTERNALS__: { invoke: (cmd: string, args: unknown) => Promise<unknown> } };
    const inner = w.__TAURI_INTERNALS__.invoke;
    w.__busy = true;
    w.__TAURI_INTERNALS__.invoke = async (cmd, args) => {
      if (cmd === 'notes_save' && w.__busy) throw new Error('The library is busy.');
      return inner(cmd, args);
    };
  });
  const free = (on: boolean) => page.evaluate((b) => void ((window as unknown as { __busy: boolean }).__busy = b), !on);
  await notes.fill('Typed while busy');
  await expect(page.getByText('The library is busy.')).toBeVisible();
  await side(page).getByRole('link', { name: /^Pond committee/ }).click();
  await expect(page.getByRole('heading', { level: 1, name: 'Pond committee' })).toBeVisible();
  await side(page).getByRole('link', { name: /^Heron/ }).first().click();
  await expect(notes).toHaveValue('Typed while busy');
  await free(true);
  await expect(page.getByText('Saved', { exact: true })).toBeVisible({ timeout: 8000 });
});

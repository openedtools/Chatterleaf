import { expect, test, type Page } from '@playwright/test';
import path from 'node:path';

// Phase S: drag meetings into folders and out of them (PS1), and a sidebar you can widen (PS2).
// Made-up data from mock-tauri.js: folders Planning (meeting-1, meeting-2) and People, and
// meeting-3 in no folder.
const OUT = path.join(__dirname, 'screenshots');
const MOCK = path.join(__dirname, 'mock-tauri.js');

type Call = [string, Record<string, unknown>];

async function open(page: Page, url = '/') {
  await page.addInitScript({ path: MOCK });
  await page.goto(url);
  await page.waitForLoadState('networkidle');
  await page.waitForTimeout(800);
  const toggle = page.getByRole('button', { name: 'Show meeting list' });
  if (await toggle.count()) await toggle.click();
}

const moves = async (page: Page) =>
  (await page.evaluate(() => (window as unknown as { __mockArgs: Call[] }).__mockArgs)).filter(([c]) => c === 'api_move_meeting_to_folder').map(([, a]) => a);

const sidebar = (page: Page) => page.getByRole('complementary', { name: 'Meetings sidebar' });
const folder = (page: Page, name: string) => sidebar(page).locator('[aria-expanded]').filter({ hasText: new RegExp(`^${name}`) }).first();
const meeting = (page: Page, title: string) => sidebar(page).getByRole('button', { name: title, exact: false }).filter({ hasText: title }).first();

test('drag a meeting into a closed folder: it moves and the folder stays closed (PS1)', async ({ page }) => {
  await open(page);
  const people = folder(page, 'People');
  await expect(people).toHaveAttribute('aria-expanded', 'false');
  await meeting(page, 'Course design sync').dragTo(people);
  await expect.poll(() => moves(page)).toEqual([{ meetingId: 'meeting-3', folderId: 'f2' }]);
  await expect(people).toContainText('2');
  await expect(people).toHaveAttribute('aria-expanded', 'false');
  await page.screenshot({ path: path.join(OUT, `40-sidebar-dropped-${test.info().project.name}.png`) });
});

test('drop on the Meeting notes heading takes a meeting out of its folder (PS1)', async ({ page }) => {
  await open(page);
  await folder(page, 'Planning').click();
  await meeting(page, 'Weekly planning').dragTo(sidebar(page).getByTestId('unfile-drop'));
  await expect.poll(() => moves(page)).toEqual([{ meetingId: 'meeting-1', folderId: null }]);
});

test('dropping a meeting on its own folder does nothing (PS1)', async ({ page }) => {
  await open(page);
  const planning = folder(page, 'Planning');
  await planning.click();
  await meeting(page, 'Budget review with finance').dragTo(planning);
  await page.waitForTimeout(300);
  expect(await moves(page)).toEqual([]);
});

test('the folder under a dragged meeting is highlighted (PS1)', async ({ page }) => {
  await open(page);
  const source = (await meeting(page, 'Course design sync').boundingBox())!;
  const target = (await folder(page, 'People').boundingBox())!;
  await page.mouse.move(source.x + 20, source.y + source.height / 2);
  await page.mouse.down();
  await page.mouse.move(target.x + 30, target.y + target.height / 2, { steps: 10 });
  await expect(folder(page, 'People')).toHaveAttribute('data-drop-target', 'true');
  await page.mouse.up();
});

async function dragEdgeTo(page: Page, x: number) {
  const edge = page.getByRole('separator', { name: 'Resize sidebar' });
  const box = (await edge.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + 200);
  await page.mouse.down();
  await page.mouse.move(x, box.y + 200, { steps: 8 });
  await page.mouse.up();
  return edge;
}

const sidebarWidth = async (page: Page) => (await sidebar(page).boundingBox())!.width;

test('the sidebar edge drags from about 190 to 480 px, is remembered, and resets (PS2)', async ({ page }) => {
  await open(page);
  await dragEdgeTo(page, 400);
  await expect.poll(async () => Math.abs((await sidebarWidth(page)) - 400)).toBeLessThan(6);
  // The page beside it follows
  const main = (await page.getByRole('main').boundingBox())!;
  expect(main.x).toBeGreaterThanOrEqual(394);
  await page.screenshot({ path: path.join(OUT, `41-sidebar-wide-${test.info().project.name}.png`) });

  await dragEdgeTo(page, 900);
  await expect.poll(async () => Math.round(await sidebarWidth(page))).toBe(480);
  await dragEdgeTo(page, 20);
  await expect.poll(async () => Math.round(await sidebarWidth(page))).toBe(192);

  await page.reload();
  await page.waitForLoadState('networkidle');
  const toggle = page.getByRole('button', { name: 'Show meeting list' });
  if (await toggle.count()) await toggle.click();
  await expect.poll(async () => Math.round(await sidebarWidth(page))).toBe(192);

  await page.getByRole('separator', { name: 'Resize sidebar' }).dblclick();
  await expect.poll(async () => Math.round(await sidebarWidth(page))).toBe(256);
});

test('collapsing gives the icon bar and expanding returns to the chosen width (PS2)', async ({ page }) => {
  await open(page);
  await dragEdgeTo(page, 360);
  await page.getByRole('button', { name: /Hide meeting list|Collapse/ }).first().click();
  await expect.poll(async () => Math.round(await sidebarWidth(page))).toBe(64);
  await expect(page.getByRole('separator', { name: 'Resize sidebar' })).toHaveCount(0);
  // Settings and About sit at the foot, as they do when the sidebar is open
  const settings = (await page.getByRole('button', { name: 'Settings', exact: true }).boundingBox())!;
  expect(settings.y).toBeGreaterThan(page.viewportSize()!.height - 130);
  await page.getByRole('button', { name: 'Show meeting list' }).click();
  await expect.poll(async () => Math.abs((await sidebarWidth(page)) - 360)).toBeLessThan(6);
});

test('holding a meeting over a closed folder lights it up and never opens it', async ({ page }) => {
  await open(page);
  const people = folder(page, 'People');
  const source = (await meeting(page, 'Course design sync').boundingBox())!;
  const target = (await people.boundingBox())!;
  await page.mouse.move(source.x + 20, source.y + source.height / 2);
  await page.mouse.down();
  await page.mouse.move(target.x + 30, target.y + target.height / 2, { steps: 10 });
  await page.waitForTimeout(1500);
  await expect(people).toHaveAttribute('data-drop-target', 'true');
  await expect(people).toHaveAttribute('aria-expanded', 'false');
  await page.mouse.up();
  await expect.poll(() => moves(page)).toEqual([{ meetingId: 'meeting-3', folderId: 'f2' }]);
  await expect(people).toHaveAttribute('aria-expanded', 'false');
});

test('a folder that is open stays open when a meeting is dropped in it', async ({ page }) => {
  await open(page);
  await folder(page, 'People').click();
  await meeting(page, 'Course design sync').dragTo(folder(page, 'People'));
  await expect.poll(() => moves(page)).toHaveLength(1);
  await expect(folder(page, 'People')).toHaveAttribute('aria-expanded', 'true');
});

test('Escape cancels a drag and nothing moves (PS1)', async ({ page }) => {
  await open(page);
  const source = (await meeting(page, 'Course design sync').boundingBox())!;
  const target = (await folder(page, 'People').boundingBox())!;
  await page.mouse.move(source.x + 20, source.y + source.height / 2);
  await page.mouse.down();
  await page.mouse.move(target.x + 30, target.y + target.height / 2, { steps: 10 });
  await page.keyboard.press('Escape');
  await page.mouse.up();
  await page.waitForTimeout(300);
  expect(await moves(page)).toEqual([]);
  await expect(page).toHaveURL(/\/$/);
});

test('finishing a drag does not also open the meeting (PS1)', async ({ page }) => {
  await open(page);
  await meeting(page, 'Course design sync').dragTo(folder(page, 'People'));
  await expect.poll(() => moves(page)).toHaveLength(1);
  await expect(page).not.toHaveURL(/meeting-details/);
});

test('a plain click on the sidebar edge leaves the width alone (PS2)', async ({ page }) => {
  await open(page);
  const before = Math.round(await sidebarWidth(page));
  const edge = (await page.getByRole('separator', { name: 'Resize sidebar' }).boundingBox())!;
  await page.mouse.click(edge.x + edge.width - 1, edge.y + 200);
  await page.waitForTimeout(200);
  expect(Math.round(await sidebarWidth(page))).toBe(before);
});

// New meeting in a folder (F-NM-8, AC-NM-5)
test('New meeting in a folder files the new meeting there and opens it (F-NM-8)', async ({ page }) => {
  await open(page);
  const planning = folder(page, 'Planning');
  await planning.hover();
  await sidebar(page).getByRole('button', { name: 'New meeting in Planning', exact: true }).click();
  await expect(page).toHaveURL(/meeting-details\?id=meeting-new-/);
  await expect.poll(() => moves(page)).toHaveLength(1);
  const [move] = await moves(page);
  expect(move).toMatchObject({ folderId: 'f1' });
  expect(String(move.meetingId)).toMatch(/^meeting-new-/);
  await expect(folder(page, 'Planning')).toHaveAttribute('aria-expanded', 'true');
  const started = (await page.evaluate(() => (window as unknown as { __mockArgs: Call[] }).__mockArgs)).filter(([c]) => c.startsWith('start_'));
  expect(started).toEqual([]);
  await expect(page.getByText('No recording yet')).toBeVisible();
});

test('the folder button is reachable from the keyboard (F-NM-8)', async ({ page }) => {
  await open(page);
  const button = sidebar(page).getByRole('button', { name: 'New meeting in Planning', exact: true });
  await button.focus();
  await expect(button).toBeVisible();
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL(/meeting-details\?id=meeting-new-/);
});

const isOpen = (page: Page, name: string, open: boolean) =>
  expect(folder(page, name)).toHaveAttribute('aria-expanded', open ? 'true' : 'false');

// Names in the list: the topic first, a short date after it
const withMeetings = (page: Page, list: unknown[]) =>
  page.addInitScript((meetings) => {
    const bridge = (window as unknown as { __TAURI_INTERNALS__: { invoke: (c: string, a?: unknown) => Promise<unknown> } }).__TAURI_INTERNALS__;
    const invoke = bridge.invoke;
    bridge.invoke = (c, a) => (c === 'api_get_meetings' ? Promise.resolve(meetings) : invoke(c, a));
  }, list);

const sent = async (page: Page, command: string) =>
  (await page.evaluate(() => (window as unknown as { __mockArgs: Call[] }).__mockArgs)).filter(([c]) => c === command).map(([, a]) => a);

test('a row shows the topic and a small date, and its buttons take no room until it is pointed at', async ({ page }) => {
  await page.addInitScript({ path: MOCK });
  const noon = new Date(new Date().getFullYear() - 1, 11, 16, 12).toISOString();
  const day = `${new Date().getFullYear() - 1}-12-16`;
  await withMeetings(page, [
    { id: 'meeting-1', title: `${day} Roof repair quotes for the hall`, folder_id: null, created_at: noon },
    { id: 'meeting-2', title: 'Meeting 16_12_26_14_05_09', folder_id: null, created_at: new Date().toISOString() },
  ]);
  await page.goto('/');
  await page.waitForTimeout(1200);
  const toggle = page.getByRole('button', { name: 'Show meeting list' });
  if (await toggle.count()) await toggle.click();
  const roof = meeting(page, 'Roof repair quotes');
  await expect(roof).not.toContainText(day);
  await expect(roof).toContainText(`12.16.${day.slice(2, 4)}`);
  await expect(meeting(page, 'New meeting').or(sidebar(page).getByText('New meeting')).first()).toBeVisible();
  await expect(sidebar(page).getByText('Meeting 16_12_26')).toHaveCount(0);
  await page.mouse.move(700, 500);
  const more = roof.getByRole('button', { name: 'More actions', exact: true });
  const group = more.locator('..');
  await expect.poll(async () => Math.round((await group.boundingBox())?.width ?? 0)).toBe(0);
  await page.screenshot({ path: path.join(OUT, `44-sidebar-names-${test.info().project.name}.png`) });
  await roof.hover();
  await expect.poll(async () => Math.round((await group.boundingBox())?.width ?? 0)).toBeGreaterThan(40);
});

test('right click on a folder copies or exports everything in it', async ({ page, context }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  await open(page);
  await folder(page, 'Planning').click({ button: 'right' });
  const item = (name: string | RegExp) => page.getByRole('menuitem', { name });
  await expect(item('Copy everything for AI')).toBeVisible();
  // Nothing to show until meetings are also saved as files
  await expect(item(/^Show in/)).toHaveCount(0);
  await isOpen(page, 'Planning', false);
  await page.waitForTimeout(300);
  await page.screenshot({ path: path.join(OUT, `45-folder-menu-${test.info().project.name}.png`) });
  await item('Copy everything for AI').click();
  await expect(page.getByText('Copied 2 meetings, about 1,234 words')).toBeVisible();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe('# Weekly planning');
  expect(await sent(page, 'api_bundle_text')).toEqual([{ folderId: 'f1' }]);

  await folder(page, 'Planning').click({ button: 'right' });
  await item('Export as one file…').click();
  await expect(page.getByText('Saved Planning.md')).toBeVisible();
  expect(await sent(page, 'api_bundle_save_file')).toEqual([{ folderId: 'f1' }]);

  await folder(page, 'Planning').click({ button: 'right' });
  await item('Export each meeting as a file…').click();
  await expect.poll(() => sent(page, 'api_bundle_save_each')).toEqual([{ folderId: 'f1' }]);

  await folder(page, 'Planning').click({ button: 'right' });
  await item('Rename').click();
  await expect(page.getByRole('dialog')).toBeVisible();
});

test('the folder menu shows its files when meetings are saved as Markdown', async ({ page }) => {
  await open(page);
  await page.evaluate(() => (window as unknown as { __TAURI_INTERNALS__: { invoke: (c: string, a: unknown) => Promise<unknown> } }).__TAURI_INTERNALS__.invoke('api_markdown_export_enable', { folder: '/tmp/notes' }));
  await folder(page, 'Planning').click({ button: 'right' });
  await page.getByRole('menuitem', { name: /^Show in/ }).click();
  await expect.poll(() => sent(page, 'api_show_exported_folder')).toEqual([{ folderId: 'f1' }]);
});

test('a meeting has the menu too, from its button and the keyboard, without opening the meeting', async ({ page }) => {
  await open(page);
  const more = meeting(page, 'Course design sync').getByRole('button', { name: 'More actions', exact: true });
  await more.focus();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('menuitem', { name: 'Rename' })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(more).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('menuitem', { name: /Export each/ })).toHaveCount(0);
  await page.getByRole('menuitem', { name: 'Export as a file…' }).click();
  await expect.poll(() => sent(page, 'api_bundle_save_file')).toEqual([{ meetingId: 'meeting-3' }]);
  await expect(page).not.toHaveURL(/meeting-details/);
  await meeting(page, 'Course design sync').click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Delete' }).click();
  const ask = page.getByRole('alertdialog', { name: 'Confirm Delete' });
  await expect(ask).toContainText('Course design sync');
  await expect(ask.getByRole('button', { name: 'Cancel' })).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(ask).toHaveCount(0);
});

test('the folder list of a meeting stays put when the pointer moves into it, and has no second menu', async ({ page }) => {
  await open(page);
  const row = meeting(page, 'Course design sync');
  await row.hover();
  await row.getByRole('button', { name: 'Move to folder' }).click();
  const list = page.getByRole('dialog');
  await page.waitForTimeout(300);
  const before = (await list.boundingBox())!;
  await page.mouse.move(before.x + 60, before.y + before.height - 20, { steps: 6 });
  await page.waitForTimeout(300);
  expect(Math.abs((await list.boundingBox())!.x - before.x)).toBeLessThan(2);
  await page.mouse.click(before.x + 60, before.y + 60, { button: 'right' });
  await expect(page.getByRole('menuitem', { name: 'Copy everything for AI' })).toHaveCount(0);
});

test('a menu opened while another one is closing stays open', async ({ page }) => {
  await open(page);
  for (let i = 0; i < 4; i++) {
    await folder(page, 'Planning').click({ button: 'right' });
    await page.keyboard.press('Escape');
    await meeting(page, 'Course design sync').click({ button: 'right' });
    await page.waitForTimeout(350);
    await expect(page.getByRole('menuitem', { name: 'Export as a file…' })).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(page.getByRole('menuitem')).toHaveCount(0);
  }
});

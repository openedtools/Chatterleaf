import { expect, test, type Locator, type Page } from '@playwright/test';
import { mockCore } from './mock-core';
import { mockMore } from './mock-ae5b';
import { mockAe6 } from './mock-ae6';

// Folders (plan AE5): made, renamed and deleted in the sidebar; a meeting dragged onto a folder
// is filed there (the folder lights up and never opens, Escape cancels, "All meetings" unfiles);
// the meeting page's folder menu; a new meeting in a folder from its "+".

const SHOTS = process.env.SHOTS_DIR;

const side = (page: Page) => page.getByRole('navigation', { name: 'Library' });
const folderButton = (page: Page, name: string) =>
  side(page)
    .locator('.folder-row')
    .filter({ has: page.locator('.folder-name').getByText(name, { exact: true }) })
    .locator('button.row');
/** The number of meetings a folder shows */
const count = (page: Page, name: string) => folderButton(page, name).locator('.count');
const meetingLink = (page: Page, title: string) => side(page).getByRole('link', { name: new RegExp(`^${title}`) });
const calls = (page: Page) => page.evaluate(() => (window as unknown as { __folders: { calls: { cmd: string; args: unknown }[] } }).__folders.calls);

/** Presses on a meeting and moves the pointer over a target, without letting go */
async function dragOver(page: Page, from: Locator, to: Locator) {
  const a = (await from.boundingBox())!;
  const b = (await to.boundingBox())!;
  await page.mouse.move(a.x + 20, a.y + a.height / 2);
  await page.mouse.down();
  await page.mouse.move(a.x + 30, a.y + a.height / 2 + 4, { steps: 3 });
  await page.mouse.move(b.x + 40, b.y + b.height / 2, { steps: 8 });
}

test('makes, renames and deletes a folder, right there in the list', async ({ page }) => {
  await mockCore(page);
  await page.goto('/');
  await side(page).getByRole('button', { name: 'New folder' }).click();
  const name = side(page).getByRole('textbox', { name: 'New folder name' });
  await name.fill('garden club');
  await name.press('Enter');
  await expect(side(page).getByRole('alert')).toHaveText('There is already a folder called \u201cGarden Club\u201d.');
  await name.fill('  Seed   swap ');
  await name.press('Enter');
  await expect(folderButton(page, 'Seed swap')).toBeVisible();
  await expect(side(page).getByRole('status').first()).toHaveText('Made Seed swap.');
  // By name, as the earlier app lists them
  const names = await side(page).locator('.folder-row .folder-name').allTextContents();
  expect(names).toEqual(['Garden Club', 'Neighbourhood', 'Pond Watch', 'Seed swap']);

  // Escape leaves a new name unsaved
  await side(page).getByRole('button', { name: 'New folder' }).click();
  await side(page).getByRole('textbox', { name: 'New folder name' }).press('Escape');
  await expect(side(page).getByRole('textbox', { name: 'New folder name' })).toHaveCount(0);

  await folderButton(page, 'Seed swap').hover();
  await side(page).getByRole('button', { name: 'Seed swap folder' }).click();
  await side(page).getByRole('menuitem', { name: 'Rename' }).click();
  const rename = side(page).getByRole('textbox', { name: 'New name for Seed swap' });
  await expect(rename).toHaveValue('Seed swap');
  await rename.fill('Seed swap 2027');
  await rename.press('Enter');
  await expect(folderButton(page, 'Seed swap 2027')).toBeVisible();

  // Deleting asks in place and says the meetings stay
  await folderButton(page, 'Garden Club').hover();
  await side(page).getByRole('button', { name: 'Garden Club folder' }).click();
  await side(page).getByRole('menuitem', { name: 'Delete folder' }).click();
  const ask = side(page).getByRole('group', { name: 'Delete Garden Club?' });
  await expect(ask).toContainText('Its 3 meetings stay, in no folder.');
  await ask.getByRole('button', { name: 'Keep it' }).click();
  await expect(ask).toHaveCount(0);
  await folderButton(page, 'Garden Club').hover();
  await side(page).getByRole('button', { name: 'Garden Club folder' }).click();
  await side(page).getByRole('menuitem', { name: 'Delete folder' }).click();
  await side(page).getByRole('group', { name: 'Delete Garden Club?' }).getByRole('button', { name: 'Delete folder' }).click();
  await expect(folderButton(page, 'Garden Club')).toHaveCount(0);
  await expect(side(page).getByRole('button', { name: 'All meetings 5' })).toBeVisible();
  expect((await calls(page)).map((c) => c.cmd)).toEqual(['folder_create', 'folder_create', 'folder_rename', 'folder_delete']);
});

test('dragging a meeting onto a folder files it there; the folder lights up and never opens', async ({ page }) => {
  await mockCore(page);
  await page.goto('/');
  const heron = meetingLink(page, 'Heron sighting follow-up');
  const pond = side(page).locator('.folder-row[data-drop="folder-pond-watch"]');
  await dragOver(page, heron, folderButton(page, 'Pond Watch'));
  await expect(pond).toHaveAttribute('data-over', 'true');
  await expect(page.locator('.drag-slip')).toHaveText('Heron sighting follow-up');
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae5-folders-drag-light.png` });
  await page.mouse.up();
  await expect(side(page).getByRole('status').first()).toHaveText('Moved \u201cHeron sighting follow-up\u201d to Pond Watch.');
  await expect(count(page, 'Pond Watch')).toHaveText('2');
  // Neither the folder nor the meeting opened
  await expect(page).toHaveURL(/\/$/);
  await expect(folderButton(page, 'Pond Watch')).toHaveAttribute('aria-pressed', 'false');
  expect(await calls(page)).toEqual([{ cmd: 'meeting_move', args: { meetingId: 'meeting-heron', folderId: 'folder-pond-watch' } }]);

  // Dropped on All meetings, it leaves its folder
  await dragOver(page, heron, side(page).getByRole('button', { name: /^All meetings/ }));
  await expect(side(page).locator('.folder-row[data-drop="all"]')).toHaveAttribute('data-over', 'true');
  await page.mouse.up();
  await expect(count(page, 'Pond Watch')).toHaveText('1');

  // Escape cancels: nothing moves, and letting go after does nothing
  await dragOver(page, heron, folderButton(page, 'Neighbourhood'));
  await expect(side(page).locator('.folder-row[data-drop="folder-neighbourhood"]')).toHaveAttribute('data-over', 'true');
  await page.keyboard.press('Escape');
  await expect(page.locator('.drag-slip')).toHaveCount(0);
  await page.mouse.up();
  await expect(count(page, 'Neighbourhood')).toHaveText('0');
  expect((await calls(page)).length).toBe(2);

  // A plain click still opens the meeting
  await heron.click();
  await expect(page).toHaveURL(/meeting\/\?id=meeting-heron/);
});

test('the meeting page moves a meeting with its folder menu', async ({ page }) => {
  await mockCore(page);
  await page.goto('/meeting/?id=meeting-pond-committee');
  const menuButton = page.getByRole('button', { name: 'Move to folder' });
  await expect(menuButton).toHaveText('Garden Club');
  await menuButton.click();
  const menu = page.getByRole('menu', { name: 'Move to folder' });
  await expect(menu.getByRole('menuitemradio', { name: 'Garden Club' })).toHaveAttribute('aria-checked', 'true');
  await expect(menu.getByRole('menuitemradio', { name: 'Garden Club' })).toBeFocused();
  // Escape closes it, back on the button
  await page.keyboard.press('Escape');
  await expect(menu).toHaveCount(0);
  await expect(menuButton).toBeFocused();

  await menuButton.click();
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('ArrowDown');
  await expect(menu.getByRole('menuitemradio', { name: 'Pond Watch' })).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(menuButton).toHaveText('Pond Watch');
  await expect(count(page, 'Pond Watch')).toHaveText('2');
  await menuButton.click();
  await menu.getByRole('menuitemradio', { name: 'No folder' }).click();
  await expect(menuButton).toHaveText('No folder');
  expect(await calls(page)).toEqual([
    { cmd: 'meeting_move', args: { meetingId: 'meeting-pond-committee', folderId: 'folder-pond-watch' } },
    { cmd: 'meeting_move', args: { meetingId: 'meeting-pond-committee', folderId: null } },
  ]);
});

// AE6: the folder's "+" makes a meeting with notes only, filed there, as the earlier app does
// (it used to open Home ready to record into the folder)
test('a folder’s + starts a new meeting in that folder', async ({ page }) => {
  await mockCore(page);
  await mockMore(page);
  await mockAe6(page);
  await page.goto('/');
  await folderButton(page, 'Neighbourhood').hover();
  await side(page).getByRole('button', { name: 'New meeting in Neighbourhood' }).click();
  await expect(page).toHaveURL(/\/meeting\/\?id=meeting-new-1/);
  await expect(page.getByRole('textbox', { name: 'My notes' })).toBeFocused();
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae5-folders-new-meeting-light.png` });
  const made = await page.evaluate(() => (window as unknown as { __ae6: { calls: { cmd: string; args: { folderId: string } }[] } }).__ae6.calls.find((c) => c.cmd === 'meeting_create'));
  expect(made?.args.folderId).toBe('folder-neighbourhood');
});

for (const scheme of ['light', 'dark'] as const) {
  test(`folders look like paper leaves, light and dark (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await mockCore(page);
    await page.goto('/meeting/?id=meeting-lily-pads');
    await expect(page.getByRole('button', { name: 'Move to folder' })).toHaveText('Pond Watch');
    await folderButton(page, 'Garden Club').hover();
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae5-folders-${scheme}.png` });
  });
}

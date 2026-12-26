import { expect, test, type Page } from '@playwright/test';
import { mockCore } from './mock-core';
import { mockConnections, type ConnectionsMock } from './mock-connections';

// AE5c: Connections (sync, the Markdown export, the Claude connector), General (the look and the
// keys), the release notes in About, and the "recorded on" label on another device's meeting.

const SHOTS = process.env.SHOTS_DIR;
const calls = (page: Page) => page.evaluate(() => (window as unknown as { __connections: { calls: { cmd: string; args: Record<string, unknown> }[] } }).__connections.calls);
const open = async (page: Page, section: string, mock: ConnectionsMock = {}) => {
  await mockCore(page);
  await mockConnections(page, mock);
  await page.goto(`/settings/?section=${section}`);
};

test('sync asks before anything is written, says what joining does, then reports plainly', async ({ page }) => {
  await open(page, 'connections');
  const sheet = page.getByRole('region', { name: 'Connections' });
  await expect(sheet.getByTestId('sync-line')).toHaveText('Off. Your meetings stay on this computer.');
  await sheet.getByRole('switch', { name: 'Sync with my other devices' }).click();
  const confirm = page.getByRole('dialog', { name: 'Turn sync on' });
  await expect(confirm).toContainText('A Chatterleaf library is already here');
  await expect(confirm).toContainText('adds 4 meetings from your other devices');
  await expect(confirm).toContainText('makes 1 folder with the same name into one');
  await expect(confirm).toContainText("copied to Apple\u2019s iCloud");
  // Nothing was turned on yet
  expect((await calls(page)).map((c) => c.cmd)).not.toContain('sync_turn_on');
  await confirm.getByRole('button', { name: 'Join this library' }).click();
  await expect(sheet.getByTestId('sync-line')).toHaveText(/^Synced just now\./);
  await expect(sheet.getByRole('switch', { name: 'Sync with my other devices' })).toHaveAttribute('aria-checked', 'true');
  await expect(sheet.getByRole('group', { name: 'Also in this library' })).toContainText('iPhone');

  // Removing this computer's files asks a second time
  await sheet.getByRole('button', { name: 'Remove\u2026' }).click();
  expect((await calls(page)).map((c) => c.cmd)).not.toContain('sync_remove_files');
  await sheet.getByRole('button', { name: 'Yes, remove them' }).click();
  await expect(sheet.getByRole('status').filter({ hasText: '9 files removed, 1 changed file left in place.' })).toBeVisible();
});

test('the Markdown export writes only after a folder is confirmed, and replaces a changed file only on a second press', async ({ page }) => {
  await open(page, 'connections', { changed: true, syncOn: true });
  const sheet = page.getByRole('region', { name: 'Connections' });
  await expect(sheet.getByTestId('sync-line')).toContainText('Synced 2 minutes ago. 2 meetings came in.');
  const row = sheet.getByRole('group', { name: 'Changed in another app' });
  await expect(row).toContainText('Heron count');
  await row.getByRole('button', { name: 'Replace Heron count' }).click();
  expect((await calls(page)).map((c) => c.cmd)).not.toContain('markdown_replace');
  await row.getByRole('button', { name: 'Replace it' }).click();
  await expect(row).toHaveCount(0);

  await sheet.getByRole('switch', { name: 'Copy meetings as Markdown' }).click();
  await expect(sheet.getByRole('switch', { name: 'Copy meetings as Markdown' })).toHaveAttribute('aria-checked', 'false');
  await sheet.getByRole('switch', { name: 'Copy meetings as Markdown' }).click();
  const confirm = page.getByRole('dialog', { name: 'Turn the Markdown export on' });
  await expect(confirm).toContainText('/made/up/Notes/Meetings');
  expect((await calls(page)).map((c) => c.cmd)).not.toContain('markdown_turn_on');
  await confirm.getByRole('button', { name: 'Write the files' }).click();
  await expect(sheet.getByRole('status').filter({ hasText: '5 files written.' })).toBeVisible();
});

test('the Claude connector is added, tested, and its settings shown to copy', async ({ page, context }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  await open(page, 'connections');
  const sheet = page.getByRole('region', { name: 'Connections' });
  await expect(sheet.getByTestId('connector-line')).toHaveText('Not added to Claude Desktop yet.');
  await expect(sheet.getByRole('group', { name: 'Add it by hand' }).locator('pre')).toContainText('"--mcp"');
  await sheet.getByRole('switch', { name: 'Let Claude read my meetings' }).click();
  await expect(sheet.getByTestId('connector-line')).toContainText('Added.');
  await sheet.getByRole('button', { name: 'Test', exact: true }).click();
  await expect(sheet.getByTestId('connector-test')).toHaveText('The connector works: Claude can read your meetings. (5 meetings)');
  await sheet.getByRole('button', { name: 'Copy settings' }).click();
  await expect(sheet.getByRole('button', { name: 'Copied' })).toBeVisible();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toContain('"quire"');
});

test('a meeting from another device says where it was recorded', async ({ page }) => {
  await mockCore(page);
  await mockConnections(page, { elsewhere: { 'meeting-heron': 'iPhone' } });
  await page.goto('/meeting/?id=meeting-heron');
  await expect(page.getByTestId('recorded-on')).toHaveText('Recorded on iPhone, read only');
  await page.goto('/meeting/?id=meeting-lily-pads');
  await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
  await expect(page.getByTestId('recorded-on')).toHaveCount(0);
});

test('appearance, text size and less motion apply at once and survive a reload', async ({ page }) => {
  await open(page, 'general');
  const sheet = page.getByRole('region', { name: 'General' });
  const html = page.locator('html');
  await sheet.getByRole('radio', { name: /^Dark/ }).check();
  await expect(html).toHaveAttribute('data-theme', 'dark');
  await sheet.getByRole('combobox', { name: 'Text size' }).selectOption('large');
  await expect(html).toHaveAttribute('data-text-size', 'large');
  await sheet.getByRole('switch', { name: 'Less motion' }).click();
  await expect(html).toHaveAttribute('data-motion', 'reduce');
  const paper = await page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue('--paper').trim());
  expect(paper).toBe('31 27 23');
  await page.reload();
  // Set before the first paint, by the script in the head
  await expect(html).toHaveAttribute('data-theme', 'dark');
  await expect(html).toHaveAttribute('data-text-size', 'large');
  // Larger text still fills the window, no more
  const fits = await page.evaluate(() => document.documentElement.scrollHeight <= window.innerHeight + 1);
  expect(fits).toBe(true);
  await sheet.getByRole('radio', { name: /^As the system is/ }).check();
  await sheet.getByRole('combobox', { name: 'Text size' }).selectOption('normal');
  await expect(html).not.toHaveAttribute('data-theme', /.+/);
  await expect(html).not.toHaveAttribute('data-text-size', /.+/);
});

test('light chosen here wins over a dark system', async ({ page }) => {
  await page.emulateMedia({ colorScheme: 'dark' });
  await open(page, 'general');
  await page.getByRole('region', { name: 'General' }).getByRole('radio', { name: /^Light/ }).check();
  expect(await page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue('--paper').trim())).toBe('250 246 238');
});

test('every Connections and General control is reached by the keyboard, with a name', async ({ page }) => {
  for (const section of ['connections', 'general']) {
    await open(page, section, { syncOn: true, changed: true });
    const sheet = page.getByRole('region', { name: section === 'general' ? 'General' : 'Connections' });
    await expect(sheet.getByRole('heading', { level: 2 })).toBeVisible();
    await expect(section === 'general' ? sheet.getByRole('radio').first() : sheet.getByTestId('connector-line')).toBeVisible();
    await expect(section === 'general' ? sheet.getByRole('combobox') : sheet.getByRole('group', { name: 'Changed in another app' })).toBeVisible();
    const controls = sheet.locator('button, select, input, [tabindex="0"]');
    const n = await controls.count();
    expect(n).toBeGreaterThan(3);
    for (let i = 0; i < n; i++) {
      const c = controls.nth(i);
      const name = await c.evaluate((el) => {
        const label = el.getAttribute('aria-label') ?? el.getAttribute('aria-labelledby')?.split(' ').map((id) => document.getElementById(id)?.textContent ?? '').join(' ');
        return (label || el.textContent || (el as HTMLInputElement).labels?.[0]?.textContent || '').trim();
      });
      expect(name, `control ${i} in ${section} has a name`).not.toBe('');
      expect(await c.evaluate((el) => (el as HTMLElement).tabIndex >= 0)).toBe(true);
    }
    // Tab reaches the first switch and shows where focus is
    await sheet.getByRole('switch').first().focus();
    const outline = await sheet.getByRole('switch').first().evaluate((el) => getComputedStyle(el).outlineStyle);
    expect(outline).not.toBe('none');
  }
});

test('About shows the release notes of a newer version', async ({ page }) => {
  await open(page, 'about', { update: { available: '0.2.0', notes: 'Sync with the iPhone and iPad.\nMarkdown files for Obsidian.' } });
  await page.getByRole('button', { name: 'Check for updates' }).click();
  await expect(page.getByTestId('release-notes')).toContainText('Markdown files for Obsidian.');
  await expect(page.getByRole('region', { name: 'What is new in 0.2.0' })).toBeVisible();
});

for (const scheme of ['light', 'dark'] as const) {
  test(`Connections and General look right in ${scheme}`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await open(page, 'connections', { syncOn: true, changed: true, elsewhere: { 'meeting-heron': 'iPhone' } });
    await expect(page.getByTestId('sync-line')).toContainText('Synced');
    await expect(page.getByTestId('connector-line')).toBeVisible();
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae5c-connections-${scheme}.png`, fullPage: true });
    await page.getByRole('region', { name: 'Connections' }).getByRole('switch', { name: 'Sync with my other devices' }).click();
    await page.getByRole('region', { name: 'Connections' }).getByRole('switch', { name: 'Sync with my other devices' }).click();
    await expect(page.getByRole('dialog', { name: 'Turn sync on' })).toBeVisible();
    if (SHOTS) await page.getByRole('dialog', { name: 'Turn sync on' }).screenshot({ path: `${SHOTS}/new-desktop-ae5c-sync-confirm-${scheme}.png` });
    await page.goto('/settings/?section=general');
    await expect(page.getByRole('region', { name: 'General' }).getByRole('radio').first()).toBeVisible();
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae5c-general-${scheme}.png` });
    await page.goto('/meeting/?id=meeting-heron');
    await expect(page.getByTestId('recorded-on')).toBeVisible();
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae5c-recorded-on-${scheme}.png` });
  });
}

test('a folder that is not a library becomes one only when asked, and the question takes the focus', async ({ page }) => {
  await open(page, 'connections', { notLibrary: true });
  const sheet = page.getByRole('region', { name: 'Connections' });
  await sheet.getByRole('switch', { name: 'Sync with my other devices' }).click();
  const confirm = page.getByRole('dialog', { name: 'Turn sync on' });
  await expect(confirm).toContainText('This folder is not a Chatterleaf library yet.');
  await expect(confirm.getByRole('button', { name: 'Start a new library here' })).toBeFocused();
  expect((await calls(page)).map((c) => c.cmd)).not.toContain('sync_turn_on');
  await page.keyboard.press('Enter');
  await expect(sheet.getByTestId('sync-line')).toHaveText(/^Synced just now\./);
  const on = (await calls(page)).find((c) => c.cmd === 'sync_turn_on');
  expect(on?.args).toMatchObject({ startNew: true });
});

test('joining a library never asks to start a new one', async ({ page }) => {
  await open(page, 'connections');
  await page.getByRole('region', { name: 'Connections' }).getByRole('switch', { name: 'Sync with my other devices' }).click();
  await page.getByRole('dialog', { name: 'Turn sync on' }).getByRole('button', { name: 'Join this library' }).click();
  const on = (await calls(page)).find((c) => c.cmd === 'sync_turn_on');
  expect(on?.args).toMatchObject({ startNew: false });
});

test('the keyboard stays in the changed files list after Replace', async ({ page }) => {
  await open(page, 'connections', { changed: true, twoChanged: true, syncOn: true });
  const row = page.getByRole('group', { name: 'Changed in another app' });
  await row.getByRole('button', { name: 'Replace Heron count' }).focus();
  await page.keyboard.press('Enter');
  await expect(row.getByRole('button', { name: 'Replace it' })).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(row.getByRole('button', { name: 'Replace Lily pad survey' })).toBeFocused();
  await page.keyboard.press('Enter');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('switch', { name: 'Copy meetings as Markdown' })).toBeFocused();
});

test('the Markdown question takes the focus when it opens', async ({ page }) => {
  await open(page, 'connections');
  await page.getByRole('switch', { name: 'Copy meetings as Markdown' }).click();
  await expect(page.getByRole('dialog', { name: 'Turn the Markdown export on' }).getByRole('button', { name: 'Write the files' })).toBeFocused();
});

test('when the earlier app cannot be told, sync says so and offers Sync anyway', async ({ page }) => {
  await open(page, 'connections', { syncOn: true, cannotTell: true });
  const sheet = page.getByRole('region', { name: 'Connections' });
  await expect(sheet).toContainText('could not tell whether the earlier Chatterleaf app is open');
  await sheet.getByRole('button', { name: 'Sync anyway' }).click();
  await expect(sheet.getByRole('button', { name: 'Sync anyway' })).toHaveCount(0);
  expect((await calls(page)).map((c) => c.cmd)).toContain('sync_anyway');
});

test('a Mac on another folder is told the iPhone uses iCloud, and changes over on a yes', async ({ page }) => {
  await open(page, 'connections', { syncOn: true, phoneInICloud: true });
  await expect(page.getByText('Your iPhone or iPad uses iCloud')).toBeVisible();
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/desktop-icloud-settings.png` });
  await page.getByRole('button', { name: 'Use it on this Mac' }).click();
  const confirm = page.getByRole('dialog', { name: 'Turn sync on' });
  await expect(confirm).toContainText('own folder');
  await expect(confirm).not.toContainText('iCloud~com');
  await expect(confirm).toContainText('The folder used now stays as it is');
  await expect(confirm).toContainText('paste each one here once');
  if (SHOTS) await confirm.screenshot({ path: `${SHOTS}/desktop-icloud-confirm.png` });
  expect((await calls(page)).map((c) => c.cmd)).not.toContain('sync_turn_on');
  await confirm.getByRole('button', { name: 'Join this library' }).click();
  const on = (await calls(page)).find((c) => c.cmd === 'sync_turn_on');
  expect(on?.args).toMatchObject({ folder: '/made/up/Library/Mobile Documents/iCloud~com~openedtools~notes/Documents', startNew: false });
  await expect(page.getByText('Your iPhone or iPad uses iCloud')).toHaveCount(0);
});

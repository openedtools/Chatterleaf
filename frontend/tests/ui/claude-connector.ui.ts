import { expect, test, type Page } from '@playwright/test';
import path from 'node:path';

// Connect to Claude (spec F-MCP-2; AC-MCP-2), against the mocked Tauri core.
const OUT = path.join(__dirname, 'screenshots');
const MOCK = path.join(__dirname, 'mock-tauri.js');

type Call = [string, Record<string, unknown>];

async function openSettings(page: Page, state?: string) {
  if (state) await page.addInitScript((s) => { (window as unknown as { __mockClaude: string }).__mockClaude = s; }, state);
  await page.addInitScript({ path: MOCK });
  await page.goto('/settings');
  await page.waitForLoadState('networkidle');
  await page.waitForTimeout(800);
}

const named = async (page: Page, cmd: string) =>
  (await page.evaluate(() => (window as unknown as { __mockArgs: Call[] }).__mockArgs)).filter(([c]) => c === cmd);

const card = (page: Page) => page.locator('section[aria-labelledby="claude-connector-title"]');

test('nothing changes until Add is clicked, and Remove takes it out again', async ({ page }) => {
  await openSettings(page);
  const section = card(page);
  await section.scrollIntoViewIfNeeded();
  await expect(section.getByRole('heading', { name: 'Connect to Claude' })).toBeVisible();
  await expect(section).toContainText('Not connected.');
  await expect(section).toContainText('never change or delete them');
  expect(await named(page, 'api_claude_connector_add')).toEqual([]);
  await expect(section.locator('code')).toHaveText('claude mcp add quire -- "/Applications/Chatterleaf.app/Contents/MacOS/quire" --mcp');
  await page.screenshot({ path: path.join(OUT, `11-claude-connector-${test.info().project.name}.png`), fullPage: true, animations: 'disabled' });

  await section.getByRole('button', { name: /^Add .+ to Claude Desktop$/ }).click();
  expect(await named(page, 'api_claude_connector_add')).toHaveLength(1);
  await expect(section).toContainText('Connected to Claude Desktop');
  await expect(section.getByRole('button', { name: /^Add / })).toHaveCount(0);

  await section.getByRole('button', { name: 'Remove from Claude Desktop' }).click();
  expect(await named(page, 'api_claude_connector_remove')).toHaveLength(1);
  await expect(section).toContainText('Not connected.');
});

test('an unreadable Claude Desktop settings file is left alone', async ({ page }) => {
  await openSettings(page, 'unreadable');
  const section = card(page);
  await expect(section.getByRole('alert')).toContainText('will not change it');
  await expect(section.getByRole('alert')).toContainText('claude_desktop_config.json');
  await expect(section.getByRole('button', { name: /Claude Desktop/ })).toHaveCount(0);
  await expect(section.locator('code')).toContainText('--mcp');
});

test('an entry in only some settings files can be finished or removed', async ({ page }) => {
  await openSettings(page, 'partial');
  const section = card(page);
  await expect(section).toContainText('but not all');
  await expect(section).not.toContainText('Not connected.');
  await expect(section.getByRole('button', { name: /^Add .+ to Claude Desktop$/ })).toBeVisible();
  await section.screenshot({ path: path.join(OUT, `11-claude-connector-partial-${test.info().project.name}.png`), animations: 'disabled' });
  await section.getByRole('button', { name: 'Remove from Claude Desktop' }).click();
  await expect(section).toContainText('Not connected.');
});

test('another copy of the app is offered an update, and a missing Claude Desktop is mentioned', async ({ page }) => {
  await openSettings(page, 'stale');
  await expect(card(page).getByRole('button', { name: 'Update in Claude Desktop' })).toBeVisible();
  await expect(card(page).getByRole('button', { name: 'Remove from Claude Desktop' })).toBeVisible();

  const fresh = await page.context().newPage();
  await openSettings(fresh, 'no-desktop');
  await expect(card(fresh)).toContainText('does not seem to be installed yet');
  await fresh.close();
});

test('the section works from the keyboard', async ({ page }) => {
  await openSettings(page);
  const add = card(page).getByRole('button', { name: /^Add .+ to Claude Desktop$/ });
  await add.focus();
  await page.keyboard.press('Enter');
  expect(await named(page, 'api_claude_connector_add')).toHaveLength(1);
  const remove = card(page).getByRole('button', { name: 'Remove from Claude Desktop' });
  await remove.focus();
  await page.keyboard.press(' ');
  expect(await named(page, 'api_claude_connector_remove')).toHaveLength(1);
});

import { expect, test, type Page } from '@playwright/test';
import path from 'node:path';

// The Sync screen (spec F-SYNC-1, F-SYNC-2, F-SYNC-9; AC-SYNC-8), mocked Tauri core.
const MOCK = path.join(__dirname, 'mock-tauri.js');
const FOLDER = '/Users/example/Library/Mobile Documents/com~apple~CloudDocs/Chatterleaf';

type Call = [string, Record<string, unknown>];

async function open(page: Page, enabled: boolean, home = false) {
  await page.addInitScript({ path: MOCK });
  await page.addInitScript(
    ({ on, folder }) => {
      const state = {
        enabled: on,
        folder: on ? folder : null,
        last_export_at: on ? '2026-11-02T10:00:00.000Z' : null,
        last_report: on ? { written: 0, unchanged: 12, changed_in_vault: 1, moved: 0, deleted: 0, failed: 0, notes: 10, people: 1, folders: 1, verified: true } : null,
        suggested_folder: folder,
        last_read: on ? { added: 0, updated: 0, removed: 0, waiting: 2, skipped: 0 } : null,
        devices: on ? ['Mac', 'iPhone'] : [],
        long_path: false,
      };
      const internals = (window as unknown as { __TAURI_INTERNALS__: { invoke: (c: string, a?: Record<string, unknown>) => Promise<unknown> } }).__TAURI_INTERNALS__;
      const base = internals.invoke.bind(internals);
      internals.invoke = async (cmd, args = {}) => {
        const result = await base(cmd, args);
        if (cmd === 'api_vault_status') return { ...state };
        if (cmd === 'api_vault_preview') return { found: true, to_add: 20, to_share: 4, to_combine: 1, leaves_current: on };
        if (cmd === 'api_vault_enable') {
          state.enabled = true;
          state.folder = String(args.folder);
          return { ...state };
        }
        if (cmd === 'api_vault_disable') {
          state.enabled = false;
          return { ...state };
        }
        if (cmd === 'api_vault_remove_files') {
          state.enabled = false;
          return { removed: 14, kept: 1 };
        }
        return result;
      };
    },
    { on: enabled, folder: FOLDER },
  );
  await page.goto(home ? '/' : '/settings');
  await page.waitForLoadState('networkidle');
  if (home) return;
  await page.getByRole('tab', { name: 'Sync' }).click();
  await page.waitForTimeout(400);
}

const named = async (page: Page, cmd: string) =>
  (await page.evaluate(() => (window as unknown as { __mockArgs: Call[] }).__mockArgs)).filter(([c]) => c === cmd);

test('a library already in iCloud Drive is found, and says what joining does', async ({ page }, info) => {
  await open(page, false);
  const card = page.getByRole('status').filter({ hasText: 'Found your Chatterleaf library' });
  await expect(card).toContainText('20 meetings will be added to this computer.');
  await expect(card).toContainText('4 meetings from this computer will be shared.');
  await expect(card).toContainText('1 folder with the same name will be combined.');
  await page.screenshot({ path: `tests/ui/screenshots/sync-join-${info.project.name}.png` });
});

test('changing the folder says the other devices stop following', async ({ page }) => {
  await open(page, true);
  await page.evaluate((folder) => {
    const internals = (window as unknown as { __TAURI_INTERNALS__: { invoke: (c: string, a?: Record<string, unknown>) => Promise<unknown> } }).__TAURI_INTERNALS__;
    const base = internals.invoke.bind(internals);
    internals.invoke = async (cmd, args) => (cmd === 'api_vault_pick_folder' ? `${folder}-other` : base(cmd, args));
  }, FOLDER);
  await page.getByRole('button', { name: 'Change folder' }).click();
  await expect(page.getByRole('dialog').getByText(/They stop getting new meetings from this computer/)).toBeVisible();
});

test('nothing is written until the folder is chosen and the iCloud disclosure is accepted', async ({ page }) => {
  await open(page, false);
  await page.getByRole('button', { name: 'Join' }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog.getByText(/Apple's iCloud software uploads the files, not this app/)).toBeVisible();
  await expect(dialog.getByText(/Without Advanced Data Protection/)).toBeVisible();
  await expect(dialog.getByText(/Audio, voiceprints, API keys and settings are never written there/)).toBeVisible();
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  expect(await named(page, 'api_vault_enable')).toHaveLength(0);

  await page.getByRole('button', { name: 'Join' }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Join' }).click();
  expect((await named(page, 'api_vault_enable')).at(-1)?.[1]).toEqual({ folder: FOLDER });
  await expect(page.getByText(/Audio is never put in this folder/)).toBeVisible();
});

test('the status says how sync is doing and what was left alone; turning off keeps the files', async ({ page }) => {
  await open(page, true);
  await expect(page.getByText('Waiting for 2 meetings to arrive.')).toBeVisible();
  await expect(page.getByRole('status').filter({ hasText: '1 file was changed in the folder' })).toBeVisible();
  await page.getByRole('switch', { name: 'Sync your devices' }).click();
  expect(await named(page, 'api_vault_disable')).toHaveLength(1);
  expect(await named(page, 'api_vault_remove_files')).toHaveLength(0);
});

test("removing this computer's files is a separate, confirmed action", async ({ page }) => {
  await open(page, true);
  await page.getByRole('button', { name: "Remove this computer's files" }).click();
  await expect(page.getByRole('dialog').getByText(/so do your meetings in Chatterleaf/)).toBeVisible();
  await page.getByRole('dialog').getByRole('button', { name: 'Cancel' }).click();
  expect(await named(page, 'api_vault_remove_files')).toHaveLength(0);
  await page.getByRole('button', { name: "Remove this computer's files" }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Remove the files' }).click();
  expect(await named(page, 'api_vault_remove_files')).toHaveLength(1);
});

test('the home page offers the library it found, and Not now is remembered', async ({ page }, info) => {
  await page.setViewportSize({ width: 1100, height: 700 }); // the window's size when it first opens
  await open(page, false, true);
  const offer = page.getByRole('region', { name: 'Found your Chatterleaf library in iCloud Drive' });
  await expect(offer).toContainText('20 meetings will be added to this computer.');
  await page.screenshot({ path: path.join(__dirname, 'screenshots', `library-offer-${info.project.name}.png`) });
  // It never covers the recording controls below it
  const main = page.getByRole('main');
  const [card, last, below] = await Promise.all([offer, main.getByRole('button', { name: 'New meeting' }), main.getByText('Transcript only')].map((l) => l.first().boundingBox()));
  expect(card!.y).toBeGreaterThan(0);
  await expect(page.locator('[data-home-hills]')).toBeHidden();
  expect(last!.y).toBeGreaterThan(card!.y + card!.height);
  expect(below!.y).toBeGreaterThan(last!.y + last!.height);
  await offer.getByRole('button', { name: 'Join' }).click();
  await page.getByRole('button', { name: 'Cancel' }).click();
  expect(await named(page, 'api_vault_enable')).toEqual([]);
  await offer.getByRole('button', { name: 'Join' }).click();
  await page.getByRole('dialog').or(page.getByRole('alertdialog')).getByRole('button', { name: 'Join' }).click();
  await expect(offer).toHaveCount(0);
  expect((await named(page, 'api_vault_enable'))[0][1]).toEqual({ folder: FOLDER });

  await page.reload();
  await offer.getByRole('button', { name: 'Not now' }).click();
  await page.reload();
  await page.waitForLoadState('networkidle');
  await page.waitForTimeout(800);
  await expect(offer).toHaveCount(0);
});

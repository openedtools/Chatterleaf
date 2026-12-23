import { expect, test, type Page } from '@playwright/test';
import { mockCore } from './mock-core';
import { mockMore } from './mock-ae5b';
import { mockPeople, peopleCalls, type PeopleOptions } from './mock-people';

// Parity, sidebar: rows with a leaf and a short date, the icon bar, and a folder's files shown.

const SHOTS = process.env.SHOTS_DIR;
const bar = (page: Page) => page.getByRole('navigation', { name: 'Library' });
const ready = async (page: Page, options: PeopleOptions = {}, url = '/') => {
  // The day the sample library is read on
  await page.clock.setFixedTime(new Date('2026-12-16T18:00:00Z'));
  await mockCore(page);
  await mockMore(page);
  await mockPeople(page, options);
  await page.goto(url);
};

// The folder's "..." shows under the pointer or the focus
const openMenu = async (page: Page) => {
  await bar(page).locator('.folder-row', { hasText: 'Garden Club' }).hover();
  await bar(page).getByRole('button', { name: 'Garden Club folder' }).click();
};

test('rows show a leaf in the folder colour and a short date', async ({ page }) => {
  await ready(page);
  const row = bar(page).locator('.meeting-row', { hasText: 'Pond committee' });
  await expect(row.locator('.when')).toHaveText('Nov 12 · 32 min');
  await expect(row).toHaveAttribute('title', 'Garden Club');
  const colour = (title: string) => bar(page).locator('.meeting-row', { hasText: title }).locator('svg').first().evaluate((el) => el.innerHTML);
  expect(await colour('Pond committee')).toBe(await colour('Planting plan'));
  expect(await colour('Pond committee')).not.toBe(await colour('Lily pad survey'));
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/sidebar-light.png` });
});

test('today shows the time, last year the numbers, and a default name reads New meeting', async ({ page }) => {
  await mockCore(page);
  await mockMore(page);
  await mockPeople(page);
  await page.addInitScript(() => {
    const t = (window as unknown as { __TAURI_INTERNALS__: { invoke: (c: string, a: unknown) => Promise<unknown> } }).__TAURI_INTERNALS__;
    const inner = t.invoke;
    t.invoke = async (cmd, args) => {
      const out = (await inner(cmd, args)) as { meetings?: { title: string; created_at: string }[] };
      if (!out || typeof out !== 'object' || !Array.isArray(out.meetings)) return out;
      const change = [
        // With no notes: with some, the list shows how they begin (typed.spec.ts)
        { title: 'Meeting, 16 Dec 2026 14:05', created_at: '2026-12-16T14:05:00.000Z', opening: null },
        { title: 'Recording, 9 Dec 2026 08:30', created_at: '2026-12-09T08:30:00.000Z' },
        { title: '2025-12-16 Budget review', created_at: '2025-12-16T14:05:00.000Z' },
      ];
      return { ...out, meetings: out.meetings.map((m, i) => ({ ...m, ...change[i] })) };
    };
  });
  await page.clock.setFixedTime(new Date('2026-12-16T18:00:00Z'));
  await page.goto('/');
  const rows = bar(page).locator('.meeting-row');
  await expect(rows.nth(0).locator('.title')).toHaveText('New meeting');
  await expect(rows.nth(0).locator('.when')).toHaveText(/^2:05\sPM · /);
  await expect(rows.nth(1).locator('.title')).toHaveText('New recording');
  await expect(rows.nth(1).locator('.when')).toHaveText(/^Dec 9, 8:30\sAM · /);
  await expect(rows.nth(2).locator('.title')).toHaveText('Budget review');
  await expect(rows.nth(2).locator('.when')).toHaveText(/^12\.16\.25 · /);
  // The saved name stays in reach
  await expect(rows.nth(2)).toHaveAttribute('title', /^2025-12-16 Budget review/);
});

for (const scheme of ['light', 'dark'] as const) {
  test(`the sidebar folds to icons and comes back as it was (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await ready(page);
    const handle = page.getByRole('separator', { name: 'Resize sidebar' });
    await handle.focus();
    await page.keyboard.press('ArrowRight');
    const wide = (await bar(page).boundingBox())!.width;
    await bar(page).getByRole('button', { name: 'Hide meeting list' }).press('Enter');
    const show = bar(page).getByRole('button', { name: 'Show meeting list' });
    await expect(show).toBeFocused();
    expect((await bar(page).boundingBox())!.width).toBeLessThan(70);
    await expect(handle).toHaveCount(0);
    await expect(bar(page).locator('.meeting-row')).toHaveCount(0);
    await expect(bar(page).getByRole('link', { name: 'Home' })).toHaveAttribute('aria-current', 'page');
    for (const name of ['People', 'Settings']) await expect(bar(page).getByRole('link', { name })).toBeVisible();
    await expect(bar(page).getByRole('button', { name: 'New meeting' })).toBeVisible();
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/folded-${scheme}.png` });
    // Kept for next time
    await page.reload();
    await expect(show).toBeVisible();
    await show.click();
    await expect(bar(page).getByRole('button', { name: 'Hide meeting list' })).toBeFocused();
    expect((await bar(page).boundingBox())!.width).toBeCloseTo(wide, 0);
  });
}

test('the find keys open the folded list at its search field', async ({ page }) => {
  await ready(page);
  await bar(page).getByRole('button', { name: 'Hide meeting list' }).click();
  await expect(bar(page).getByRole('button', { name: 'Show meeting list' })).toBeVisible();
  await page.keyboard.press('ControlOrMeta+f');
  await expect(bar(page).getByRole('searchbox').or(bar(page).getByRole('textbox')).first()).toBeFocused();
});

test('folded in a small window, reading still hides the sidebar', async ({ page }) => {
  await page.setViewportSize({ width: 720, height: 480 });
  await ready(page, {}, '/meeting/?id=meeting-pond-committee');
  await bar(page).getByRole('button', { name: 'Hide meeting list' }).click();
  await expect(bar(page).getByRole('link', { name: 'Settings' })).toBeInViewport();
  await page.getByRole('button', { name: 'Reading view' }).click();
  await expect(bar(page)).toBeHidden();
});

test('a folder shows its files only while the export is on', async ({ page }) => {
  await ready(page, { exported: true });
  await openMenu(page);
  await page.getByRole('menuitem', { name: /^Show in (Finder|Explorer)$/ }).click();
  expect(await peopleCalls(page, 'markdown_show_folder')).toEqual([{ folderId: 'folder-garden-club' }]);
});

test('no Show in Finder without the export', async ({ page }) => {
  await ready(page);
  await openMenu(page);
  await expect(page.getByRole('menuitem', { name: 'Rename' })).toBeVisible();
  await expect(page.getByRole('menuitem', { name: /^Show in/ })).toHaveCount(0);
});

test('a folder with nothing exported says so', async ({ page }) => {
  await ready(page, { exported: true, filesProblem: 'Nothing in this folder has been exported yet.' });
  await openMenu(page);
  await page.getByRole('menuitem', { name: /^Show in/ }).click();
  await expect(page.getByText('Nothing in this folder has been exported yet.')).toBeVisible();
});

test('a folded sidebar still slides in after the welcome, at its own width', async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem('chatterleaf.sidebarFolded', '1'));
  await mockCore(page);
  await mockMore(page, { firstRun: true });
  await mockPeople(page);
  await page.goto('/');
  await page.getByRole('button', { name: 'Begin' }).click();
  await page.getByRole('button', { name: /^(Carry on|Next|Continue)/ }).click();
  await page.getByRole('button', { name: 'Start using Chatterleaf' }).click();
  await expect(page.locator('.shell')).toHaveAttribute('data-arriving', 'true');
  await expect.poll(async () => (await bar(page).boundingBox())?.width).toBe(56);
  await expect(bar(page).getByRole('button', { name: 'Show meeting list' })).toBeVisible();
});

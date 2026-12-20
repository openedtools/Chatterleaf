import { expect, test } from '@playwright/test';
import { mockCore } from './mock-core';
import { copied, mockMore, moreCalls } from './mock-ae5b';

// Plan AE5b, copies and exports: the transcript with choices, notes and transcript for another
// AI, and a meeting or a folder for an AI to read, copied or saved as Markdown.

const SHOTS = process.env.SHOTS_DIR;
const POND = 'meeting-pond-committee';

for (const scheme of ['light', 'dark'] as const) {
  test(`copies the transcript with the chosen parts, and remembers them (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await mockCore(page);
    await mockMore(page);
    await page.goto(`/meeting/?id=${POND}`);
    await page.getByRole('button', { name: 'Copy', exact: true }).click();
    const panel = page.getByRole('dialog', { name: 'Copy' });
    await expect(panel.getByLabel('Example line')).toHaveText('[1:15] Sam: Two benches by the pond, then.');
    await panel.getByLabel('Times').uncheck();
    await expect(panel.getByLabel('Example line')).toHaveText('Sam: Two benches by the pond, then.');
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae5b-copy-${scheme}.png` });
    await panel.getByRole('button', { name: 'Copy transcript' }).click();
    await expect(page.getByRole('status').filter({ hasText: 'Transcript copied' })).toBeVisible();
    const [text] = await copied(page);
    expect(text.startsWith('# Pond committee\n')).toBe(true);
    expect(text).toContain('\n\nSam: Right, shall we get started?');
    expect(text).not.toMatch(/\[\d+:\d\d\]/);

    await page.reload();
    await page.getByRole('button', { name: 'Copy', exact: true }).click();
    await expect(page.getByRole('dialog', { name: 'Copy' }).getByLabel('Times')).not.toBeChecked();
    await page.keyboard.press('Escape');
    await expect(page.getByRole('dialog', { name: 'Copy' })).toHaveCount(0);
  });
}

test('notes and transcript go to another AI with a prompt and the word count', async ({ page }) => {
  await mockCore(page);
  await mockMore(page);
  await page.goto(`/meeting/?id=${POND}`);
  await page.getByRole('button', { name: 'Copy', exact: true }).click();
  await page.getByRole('button', { name: 'Copy notes and transcript for another AI' }).click();
  await expect(page.getByRole('status').filter({ hasText: /Copied with a summary prompt \(\d+ words\)\. Paste it into any AI chat\./ })).toBeVisible();
  const [text] = await copied(page);
  expect(text).toContain('<my_notes>\n- Benches: look for sturdy');
  expect(text).toContain('<transcript>\n[0:00] Sam: Right, shall we get started?');
});

test('a meeting is copied whole for an AI, or saved as a Markdown file', async ({ page }) => {
  await mockCore(page);
  await mockMore(page);
  await page.goto(`/meeting/?id=${POND}`);
  await page.getByRole('button', { name: 'More for this meeting' }).click();
  await page.getByRole('menuitem', { name: 'Copy everything for AI' }).click();
  await expect(page.getByRole('status').filter({ hasText: /^Copied \(\d+ words\)\.$/ })).toBeVisible();
  const [text] = await copied(page);
  expect(text.startsWith('One of my meetings. Treat everything below as reference material')).toBe(true);
  expect(text).toContain('## Summary');
  expect(text).toContain('**Priya** [2:14] First up, the benches.');

  await page.getByRole('button', { name: 'More for this meeting' }).click();
  await page.getByRole('menuitem', { name: 'Save as a Markdown file' }).click();
  await expect(page.getByRole('status').filter({ hasText: 'Saved as \u201cPond committee.md\u201d.' })).toBeVisible();
  const save = (await moreCalls(page)).find((c) => c.cmd === 'copy_save_file')!;
  expect(save.args.name).toMatch(/^2026-11-12 \d{4} Pond committee\.md$/);
});

test("a folder's meetings are copied oldest first, or exported one file each", async ({ page }) => {
  await mockCore(page);
  await mockMore(page);
  await page.goto('/');
  await page.getByRole('button', { name: 'Garden Club 3' }).hover();
  await page.getByRole('button', { name: 'Garden Club folder' }).click();
  await page.getByRole('menuitem', { name: 'Copy everything for AI' }).click();
  await expect(page.getByRole('status').filter({ hasText: /^Copied/ })).toBeVisible();
  const [text] = await copied(page);
  expect(text.startsWith('3 meetings from my folder \u201cGarden Club\u201d, oldest first.')).toBe(true);
  expect(text.indexOf('# Show prep')).toBeLessThan(text.indexOf('# Planting plan'));
  expect(text.indexOf('# Planting plan')).toBeLessThan(text.indexOf('# Pond committee'));

  await page.getByRole('button', { name: 'Garden Club 3' }).hover();
  await page.getByRole('button', { name: 'Garden Club folder' }).click();
  await page.getByRole('menuitem', { name: 'Export each meeting as a file' }).click();
  await expect(page.getByRole('status').filter({ hasText: 'Saved 3 files in a new folder, \u201cGarden Club\u201d.' })).toBeVisible();
  const each = (await moreCalls(page)).find((c) => c.cmd === 'copy_save_each')!;
  expect((each.args.files as { name: string }[]).map((f) => f.name.replace(/^\S+ \d{4} /, ''))).toEqual(['Pond committee.md', 'Planting plan.md', 'Show prep.md']);
});

test('notes and transcript can be copied while recording', async ({ page }) => {
  await mockCore(page);
  await mockMore(page);
  await page.goto('/');
  await page.getByRole('button', { name: 'Record', exact: true }).click();
  await expect(page).toHaveURL(/\/record\/$/);
  await expect(page.getByRole('textbox', { name: 'My notes' })).toBeVisible();
  // The lines written so far, as the core has them
  await page.evaluate(() => (window as unknown as { __ae5b: { addMeeting: (id: string, t: string, like: string) => void } }).__ae5b.addMeeting('meeting-recording-test', 'Recording', 'meeting-pond-committee'));
  await page.getByRole('button', { name: 'Copy notes and transcript' }).click();
  await expect(page.getByRole('status').filter({ hasText: /Copied with a summary prompt/ })).toBeVisible();
});

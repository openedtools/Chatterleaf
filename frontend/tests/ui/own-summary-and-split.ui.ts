import { expect, test, type Page } from '@playwright/test';
import path from 'node:path';

// Paste my own summary (plan PW5) and "This is really two people" (PW9), mocked Tauri core.
const MOCK = path.join(__dirname, 'mock-tauri.js');
type Call = [string, Record<string, unknown>];

async function open(page: Page, url: string) {
  await page.addInitScript({ path: MOCK });
  await page.goto(url);
  await page.waitForLoadState('networkidle');
  await page.waitForTimeout(800);
}
const named = async (page: Page, cmd: string) =>
  (await page.evaluate(() => (window as unknown as { __mockArgs: Call[] }).__mockArgs)).filter(([c]) => c === cmd);
const summaryTab = (page: Page) => page.getByRole('tab', { name: 'Summary', exact: true });

test('a meeting with no summary takes one from another AI, and making a new one asks first', async ({ page }) => {
  await open(page, '/meeting-details?id=meeting-1&nosummary');
  await summaryTab(page).click();
  await page.getByRole('button', { name: 'Paste my own summary' }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog.getByRole('button', { name: 'Save summary' })).toBeDisabled();
  await dialog.getByLabel('Your summary').fill('```markdown\n# Pond plan\n\n- Buy two benches\n```');
  await dialog.getByRole('button', { name: 'Save summary' }).click();
  await expect(dialog).toHaveCount(0);
  await expect(page.getByRole('heading', { name: 'Pond plan' })).toBeVisible();
  await expect(page.getByText('Buy two benches')).toBeVisible();
  expect((await named(page, 'api_paste_meeting_summary')).at(-1)?.[1]).toEqual({ meetingId: 'meeting-1', markdown: '# Pond plan\n\n- Buy two benches' });

  await page.getByRole('button', { name: /Regenerate Summary/ }).click();
  await expect(page.getByRole('dialog')).toContainText('You pasted this summary yourself.');
  await page.getByRole('dialog').getByRole('button', { name: 'Cancel' }).click();
  expect(await named(page, 'api_process_transcript')).toEqual([]);
  await expect(page.getByRole('heading', { name: 'Pond plan' })).toBeVisible();
});

test('a summary that is there can be replaced, and the editor shows the new one', async ({ page }) => {
  await open(page, '/meeting-details?id=meeting-1');
  await expect(page.getByRole('heading', { name: 'Key points' })).toBeVisible();
  await page.getByRole('button', { name: 'Paste my own summary' }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toContainText('It takes the place of the summary that is here now.');
  await dialog.getByLabel('Your summary').fill('## My version');
  await dialog.getByRole('button', { name: 'Replace summary' }).click();
  await expect(page.getByRole('heading', { name: 'My version' })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Key points' })).toHaveCount(0);
});

test('one speaker who is really two people becomes two, ready to name', async ({ page }) => {
  await open(page, '/meeting-details?id=meeting-1');
  await page.getByRole('button', { name: 'Speakers', exact: true }).click();
  await page.getByRole('button', { name: /Alex Morgan/ }).last().click();
  await page.getByRole('button', { name: 'This is really two people' }).click();
  await expect(page.getByText('Alex Morgan is now two speakers')).toBeVisible();
  expect((await named(page, 'api_split_meeting_speaker')).at(-1)?.[1]).toEqual({ meetingId: 'meeting-1', speakerKey: 'S1' });
  await expect(page.getByRole('button', { name: /^Speaker 5/, expanded: true })).toBeVisible();
  await expect(page.getByPlaceholder('Type a name…')).toBeVisible();
});

test('when only one voice is heard, nothing changes and it says so', async ({ page }) => {
  await page.addInitScript(() => { (window as unknown as { __mockOneVoice: boolean }).__mockOneVoice = true; });
  await open(page, '/meeting-details?id=meeting-1');
  await page.getByRole('button', { name: 'Speakers', exact: true }).click();
  await page.getByRole('button', { name: /Alex Morgan/ }).last().click();
  await page.getByRole('button', { name: 'This is really two people' }).click();
  await expect(page.getByText('Only one voice could be heard in these lines.')).toBeVisible();
  await expect(page.getByText('Speakers in this meeting')).toBeVisible();
});

test('without a recording, splitting is off and says what to do instead', async ({ page }) => {
  await open(page, '/meeting-details?id=meeting-2');
  await page.getByRole('button', { name: 'Speakers', exact: true }).click();
  await page.getByRole('button', { name: /Alex Morgan/ }).last().click();
  await expect(page.getByRole('button', { name: 'This is really two people' })).toBeDisabled();
  await expect(page.getByText(/click the name on a line and choose This line only/)).toBeVisible();
});

test('a summary being made gives way to the one you paste', async ({ page }) => {
  await open(page, '/meeting-details?id=meeting-1&nosummary');
  await summaryTab(page).click();
  // The box is open when a summary starts behind it
  await page.getByRole('button', { name: 'Paste my own summary' }).click();
  await page.getByRole('dialog').getByLabel('Your summary').fill('# Pond plan');
  await page.evaluate(() => [...document.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Generate Summary')!.click());
  await expect.poll(async () => (await named(page, 'api_process_transcript')).length).toBe(1);
  await page.getByRole('dialog').getByRole('button', { name: 'Save summary' }).click();
  await expect(page.getByRole('heading', { name: 'Pond plan' })).toBeVisible();
  await expect.poll(async () => (await named(page, 'api_cancel_summary')).length).toBe(1);
  await page.waitForTimeout(6000);
  await expect(page.getByRole('heading', { name: 'Pond plan' })).toBeVisible();
  await expect(page.getByText(/Failed to/)).toHaveCount(0);
});

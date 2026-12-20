import { expect, test, type Page } from '@playwright/test';
import { mockCore } from './mock-core';

// Writing summaries on the meeting page, and the summary model in Settings (plans AE3, AE5).
// The core is stood in by mock-core; summary events are sent as the core would send them.

const SHOTS = process.env.SHOTS_DIR;

type Event = Record<string, unknown> & { meeting_id: string; state: string };
const send = (page: Page, e: Event) => page.evaluate((e) => (window as unknown as { __summary: { emit: (e: Event) => void } }).__summary.emit(e), e);
const calls = (page: Page) => page.evaluate(() => (window as unknown as { __summary: { calls: unknown[] } }).__summary.calls);

const POND = 'meeting-pond-committee';
const HERON = 'meeting-heron';

const WRITTEN = `The committee agreed seating, a tap repair and a seed swap.

## Key Decisions

- Two benches by the pond [7:10]
- Fix the leaking tap by the gate [15:03]
- Seed swap on 8 March [26:40]

## Action Items

- [ ] **Sam** orders two benches
- [ ] **Priya** arranges the tap repair

## Discussion Highlights

Benches were weighed against picnic tables; two benches won.`;

const TIMES = [
  { text: 'Two benches by the pond', at: 430 },
  { text: 'Fix the leaking tap by the gate', at: 903 },
  { text: 'Seed swap on 8 March', at: 1600 },
];

for (const scheme of ['light', 'dark'] as const) {
  test(`writes a summary as it streams, then marks the decisions on the band (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await mockCore(page);
    await page.goto(`/meeting/?id=${POND}`);
    const summary = page.getByRole('region', { name: 'Summary' });
    await expect(summary.getByRole('button', { name: 'Write again' })).toBeVisible();
    await expect(summary.getByRole('combobox', { name: 'Template' })).toHaveValue('standard_meeting');

    await summary.getByRole('button', { name: 'Write again' }).click();
    expect(await calls(page)).toEqual([{ meetingId: POND, templateId: 'standard_meeting' }]);
    await send(page, { meeting_id: POND, state: 'writing' });
    await send(page, { meeting_id: POND, state: 'text', text: WRITTEN.slice(0, 160) });
    await expect(summary.getByRole('status')).toHaveText('Writing');
    await expect(summary.getByRole('button', { name: 'Stop' })).toBeVisible();
    await expect(summary).toContainText('Two benches by the pond');
    await expect(summary).not.toContainText('Buy two benches for the pond.');
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae3-writing-${scheme}.png` });

    await send(page, { meeting_id: POND, state: 'text', text: WRITTEN.slice(160) });
    await send(page, { meeting_id: POND, state: 'done', text: WRITTEN, decision_times: TIMES });
    await expect(summary.getByRole('button', { name: 'Write again' })).toBeVisible();
    await expect(summary.getByRole('heading', { name: 'Key Decisions' })).toBeVisible();
    const marks = page.getByRole('region', { name: 'Who spoke when' }).getByRole('button', { name: /^Decision at/ });
    await expect(marks).toHaveCount(3);
    await expect(marks.first()).toHaveAccessibleName('Decision at 7:10: Two benches by the pond');
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae3-summary-${scheme}.png` });

    await marks.nth(1).click();
    await expect(page.locator('.line[data-lit="true"]')).toContainText('could you arrange the repair');

    // The times in the summary are quiet links to the same lines, not bracketed text
    await expect(summary).not.toContainText('[7:10]');
    await summary.getByRole('button', { name: 'Go to 7:10 in the transcript' }).click();
    await expect(page.locator('.line[data-lit="true"]')).toContainText('decision made: two benches');
  });
}

test('reads a long meeting in parts, and a failure says why and can be tried again', async ({ page }) => {
  await mockCore(page);
  await page.goto(`/meeting/?id=${HERON}`);
  const summary = page.getByRole('region', { name: 'Summary' });
  await expect(summary).toContainText('No summary yet.');
  await summary.getByRole('combobox', { name: 'Template' }).selectOption('daily_standup');
  await summary.getByRole('button', { name: 'Write summary' }).click();
  expect(await calls(page)).toEqual([{ meetingId: HERON, templateId: 'daily_standup' }]);
  await send(page, { meeting_id: HERON, state: 'reading', part: 2, parts: 3 });
  await expect(summary.getByRole('status')).toHaveText('Reading part 2 of 3');
  await send(page, { meeting_id: HERON, state: 'failed', message: 'Claude stopped answering. Try again.' });
  await expect(summary.getByRole('alert')).toHaveText('Claude stopped answering. Try again.');
  await expect(summary.getByRole('button', { name: 'Write summary' })).toBeVisible();
});

test('Stop keeps the earlier summary', async ({ page }) => {
  await mockCore(page);
  await page.goto(`/meeting/?id=${POND}`);
  const summary = page.getByRole('region', { name: 'Summary' });
  await summary.getByRole('button', { name: 'Write again' }).click();
  await send(page, { meeting_id: POND, state: 'writing' });
  await send(page, { meeting_id: POND, state: 'text', text: 'Half a sum' });
  await expect(summary).toContainText('Half a sum');
  await summary.getByRole('button', { name: 'Stop' }).click();
  await expect(summary.getByRole('button', { name: 'Write again' })).toBeVisible();
  await expect(summary).toContainText('Buy two benches for the pond.');
  await expect(summary).not.toContainText('Half a sum');
});

test('an automatic name shows in the title and the list', async ({ page }) => {
  await mockCore(page);
  await page.goto(`/meeting/?id=${HERON}`);
  await page.getByRole('region', { name: 'Summary' }).getByRole('button', { name: 'Write summary' }).click();
  await send(page, { meeting_id: HERON, state: 'done', text: '## Summary\nHerons visit at dawn.' });
  await send(page, { meeting_id: HERON, state: 'renamed', title: 'Heron visits at dawn' });
  await expect(page.getByRole('heading', { level: 1, name: 'Heron visits at dawn' })).toBeVisible();
  await expect(page.getByRole('navigation', { name: 'Library' }).getByRole('link', { name: /Heron visits at dawn/ })).toBeVisible();
  // Events for another meeting change nothing here
  await send(page, { meeting_id: POND, state: 'renamed', title: 'Something else' });
  await expect(page.getByRole('heading', { level: 1, name: 'Heron visits at dawn' })).toBeVisible();
});

test('chooses the summary model in Settings: cloud asks first, keys go in and never come out', async ({ page }) => {
  await mockCore(page);
  await page.goto('/settings/?section=summaries');
  const sheet = page.getByRole('region', { name: 'Summaries' });
  const who = sheet.getByRole('radiogroup', { name: 'Who writes summaries' });
  await expect(who).toBeVisible();
  // On this computer first; cloud models wait for cloud services
  await expect(who.getByRole('radio').first()).toHaveAccessibleName(/Built-in model/);
  await expect(who.getByRole('radio', { name: /Claude/ })).toBeDisabled();
  await expect(sheet.getByRole('group', { name: 'Who writes summaries' })).toContainText('Needs cloud services allowed.');

  await who.getByRole('radio', { name: /Built-in model/ }).check();
  await expect(who.getByRole('radio', { name: /Built-in model/ })).toBeChecked();
  await expect(sheet.getByRole('combobox', { name: 'Model' })).toHaveValue('qwen3.5:4b');

  // Turning cloud on asks first, right there, not in a pop-up
  await sheet.getByRole('button', { name: 'cloud services allowed' }).click();
  const privacy = page.getByRole('region', { name: 'Privacy' });
  const cloud = privacy.getByRole('switch', { name: 'Send to cloud services' });
  await expect(cloud).toBeFocused();
  await cloud.click();
  const ask = privacy.getByRole('group', { name: 'Allow cloud services?' });
  await expect(ask).toContainText('transcript and your notes go to that company');
  await expect(cloud).toHaveAttribute('aria-checked', 'false');
  await ask.getByRole('button', { name: 'Allow' }).click();
  await expect(cloud).toHaveAttribute('aria-checked', 'true');

  await page.getByRole('navigation', { name: 'Settings sections' }).getByRole('button', { name: 'Summaries' }).click();
  await who.getByRole('radio', { name: /Claude/ }).check();
  await expect(sheet.getByRole('group', { name: 'Who writes summaries' })).toContainText('Needs an API key.');
  await expect(sheet.getByRole('combobox', { name: 'Model' })).toHaveValue('claude-sonnet-5-5');
  const key = sheet.getByRole('textbox', { name: 'API key' });
  await key.fill('test-key-not-real');
  await sheet.getByRole('button', { name: 'Save key' }).click();
  await expect(key).toHaveValue('');
  await expect(key).toHaveAttribute('placeholder', 'Saved. Type to replace it.');
  await expect(sheet.getByRole('group', { name: 'Who writes summaries' })).not.toContainText('Needs an API key.');

  await sheet.getByRole('button', { name: 'Remove key' }).click();
  await expect(sheet.getByRole('group', { name: 'Who writes summaries' })).toContainText('Needs an API key.');

  // Turning cloud off needs no question
  await page.getByRole('navigation', { name: 'Settings sections' }).getByRole('button', { name: 'Privacy' }).click();
  await privacy.getByRole('switch', { name: 'Send to cloud services' }).click();
  await expect(privacy.getByRole('switch', { name: 'Send to cloud services' })).toHaveAttribute('aria-checked', 'false');
  await expect(privacy.getByRole('group', { name: 'Allow cloud services?' })).toHaveCount(0);
});

test('lists a local server’s models, and says plainly when it cannot be reached', async ({ page }) => {
  await mockCore(page);
  await page.goto('/settings/?section=summaries');
  const sheet = page.getByRole('region', { name: 'Summaries' });
  await sheet.getByRole('radio', { name: /Ollama/ }).check();
  await expect(sheet.getByLabel('Address')).toHaveValue('http://localhost:11434');
  await sheet.getByRole('button', { name: 'List models' }).click();
  await sheet.getByRole('combobox', { name: 'Model' }).selectOption('qwen2.5');
  await expect(sheet.getByRole('combobox', { name: 'Model' })).toHaveValue('qwen2.5');

  await sheet.getByRole('radio', { name: /LM Studio or another server/ }).check();
  await sheet.getByRole('button', { name: 'List models' }).click();
  await expect(sheet).toContainText('could not be reached');
});

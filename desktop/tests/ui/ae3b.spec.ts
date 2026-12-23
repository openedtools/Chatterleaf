import { expect, test, type Page } from '@playwright/test';
import { mockCore } from './mock-core';

// Ask, the transcript check, line edits, naming speakers and the people list (plan AE3b). The
// core is stood in by mock-core; check and Ask events are sent as the core would send them.

const SHOTS = process.env.SHOTS_DIR;
const POND = 'meeting-pond-committee';

type Emitter = { emit: (e: unknown) => void; calls: unknown[] };
const send = (page: Page, which: '__check' | '__ask', e: Record<string, unknown>) =>
  page.evaluate(([w, e]) => (window as unknown as Record<string, Emitter>)[w as string].emit(e), [which, e] as const);
const calls = (page: Page, which: '__check' | '__ask') => page.evaluate((w) => (window as unknown as Record<string, Emitter>)[w].calls, which);

const lit = (page: Page) => page.locator('.line[data-lit="true"]');

for (const scheme of ['light', 'dark'] as const) {
  test(`asks about a meeting; the answer streams and its real times go to their lines (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await mockCore(page);
    await page.goto(`/meeting/?id=${POND}`);
    await page.getByRole('button', { name: 'Ask about this meeting' }).click();
    const box = page.getByRole('region', { name: 'Ask about this meeting' });
    await box.getByLabel('Ask about this meeting').fill('Who is fixing the tap?');
    await box.getByRole('button', { name: 'Ask', exact: true }).click();
    const [asked] = (await calls(page, '__ask')) as { askId: string; question: string; meetingId: string }[];
    expect(asked.question).toBe('Who is fixing the tap?');
    expect(asked.meetingId).toBe(POND);
    await expect(box.getByRole('status')).toHaveText('Reading');
    await expect(box.getByRole('button', { name: 'Stop' })).toBeVisible();

    await send(page, '__ask', { ask_id: asked.askId, state: 'text', text: 'Priya is arranging the tap repair [15:03], ' });
    await send(page, '__ask', { ask_id: asked.askId, state: 'text', text: 'with a quote from the usual plumber [15:40]. The model also said [9:99] and [40:00].' });
    await send(page, '__ask', { ask_id: asked.askId, state: 'done', text: 'Priya is arranging the tap repair [15:03], with a quote from the usual plumber [15:40]. Not in the meeting: [40:00]. Your notes say to check with the plumber.' });
    await expect(box.getByRole('button', { name: 'Ask', exact: true })).toBeVisible();
    // A time that is not a line of this meeting stays plain text
    await expect(box.getByRole('button', { name: /40:00/ })).toHaveCount(0);
    await expect(box).toContainText('[40:00]');
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae3b-ask-${scheme}.png` });
    await box.getByRole('button', { name: 'Go to 15:40 in the transcript' }).click();
    await expect(lit(page)).toContainText('usual plumber');
  });
}

test('Stop ends an answer, and a failure says why', async ({ page }) => {
  await mockCore(page);
  await page.goto(`/meeting/?id=${POND}`);
  await page.getByRole('button', { name: 'Ask about this meeting' }).click();
  const box = page.getByRole('region', { name: 'Ask about this meeting' });
  await box.getByLabel('Ask about this meeting').fill('What about the benches?');
  await box.getByRole('button', { name: 'Ask', exact: true }).click();
  await box.getByRole('button', { name: 'Stop' }).click();
  await expect(box.getByRole('button', { name: 'Ask', exact: true })).toBeVisible();
  await box.getByRole('button', { name: 'Ask', exact: true }).click();
  const asked = (await calls(page, '__ask')) as { askId: string }[];
  await send(page, '__ask', { ask_id: asked[1].askId, state: 'failed', message: 'Claude needs an API key. Add one in Settings, Summaries.' });
  await expect(box.getByRole('alert')).toHaveText('Claude needs an API key. Add one in Settings, Summaries.');
});

for (const scheme of ['light', 'dark'] as const) {
  test(`asks across meetings from Home; a cited meeting opens at that moment (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await mockCore(page);
    await page.goto('/');
    await page.getByRole('button', { name: 'Ask across your meetings' }).click();
    const box = page.getByRole('region', { name: 'Ask across your meetings' });
    await box.getByLabel('Ask across your meetings').fill('When did we talk about the tap?');
    await box.getByRole('button', { name: 'Ask', exact: true }).click();
    const [asked] = (await calls(page, '__ask')) as { askId: string; meetingId: string | null }[];
    expect(asked.meetingId).toBeNull();
    await send(page, '__ask', {
      ask_id: asked.askId,
      state: 'done',
      text: 'The tap by the gate came up at the pond committee [M1 15:03], where Priya took it on [M1]. Nothing in [M3] or at [M1 40:00].',
      sources: [{ n: 1, meeting_id: POND, title: 'Pond committee', created_at: '2026-11-12T10:00:00.000Z', starts: [0, 134, 903] }],
    });
    await expect(box.getByRole('button', { name: 'M1 Pond committee' })).toBeVisible();
    // A label the answer was not given, or a moment no line starts at, stays plain
    await expect(box).toContainText('[M3]');
    await expect(box).toContainText('[M1 40:00]');
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae3b-ask-across-${scheme}.png` });
    await box.getByRole('button', { name: 'Open Pond committee at 15:03' }).click();
    await expect(page).toHaveURL(/meeting\/\?id=meeting-pond-committee&t=903/);
    await expect(lit(page)).toContainText('could you arrange the repair');
  });
}

for (const scheme of ['light', 'dark'] as const) {
  test(`checks the transcript: accept at the right place, change, accept all with one undo, skip (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await mockCore(page);
    await page.goto(`/meeting/?id=${POND}`);
    const transcript = page.getByRole('region', { name: 'Transcript' });
    // A line changed by hand before the batch: its finding no longer applies
    await transcript.locator('#line-line-04').hover();
    await transcript.getByRole('button', { name: 'Edit the line at 7:10' }).click();
    await transcript.getByLabel('Edit line').fill('Great, decision made: two of them.');
    await transcript.getByLabel('Edit line').press('Enter');

    await transcript.getByRole('button', { name: 'Check transcript' }).click();
    expect(await calls(page, '__check')).toEqual([POND]);
    await send(page, '__check', { meeting_id: POND, state: 'reading', part: 1, parts: 2 });
    await expect(transcript.getByRole('status')).toHaveText('Checking part 1 of 2');
    const fix = (id: string, start: number, text: string, find: string, at: number, replace: string, reason: string, place = at < 0 ? text.indexOf(find) : at) => ({
      line_id: id,
      start,
      line_text: text,
      lead: text.slice(0, place),
      at: place,
      find,
      replace,
      reason,
    });
    const tap = "Next, the water tap by the gate. It's still leaking, so we should get it fixed.";
    await send(page, '__check', {
      meeting_id: POND,
      state: 'done',
      suggestions: [
        fix('line-03', 746, tap, 'the', tap.indexOf('the gate'), 'that', 'the gate is named earlier'),
        fix('line-03', 746, tap, 'water tap', -1, 'garden tap', 'the gate tap is a garden tap'),
        fix('line-01', 134, 'First up, the benches. I think two would be a good number, placed by the pond.', 'benches', -1, 'seats', 'the club calls them seats'),
        fix('line-02', 337, "Agreed. Let's go with two benches then.", 'benches', -1, 'seats', 'the club calls them seats'),
        fix('line-04', 430, 'Great, decision made: two benches.', 'benches', -1, 'seats', 'the club calls them seats'),
        fix('line-05', 903, "I can't do it myself, so Priya, could you arrange the repair?", 'Priya', -1, 'Pria', 'a guess'),
      ],
    });
    const fixes = transcript.getByRole('region', { name: 'Suggested fixes' });
    await expect(fixes).toContainText('6 suggested fixes. Nothing changes until you accept.');
    // The mark sits on the finding's own "the", not the first one in the line
    await expect(fixes.getByRole('listitem', { name: 'the to that' }).locator('mark')).toHaveText('the');
    await expect(fixes.getByRole('listitem', { name: 'the to that' }).locator('.fix-line')).toContainText('tap by the gate');
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae3b-check-${scheme}.png` });

    const tapLine = transcript.locator('#line-line-03');
    await fixes.getByRole('listitem', { name: 'the to that' }).getByRole('button', { name: 'Accept' }).click();
    await expect(tapLine).toContainText('Next, the water tap by that gate.');
    await expect(tapLine).toContainText('Edited');

    // Accept with a change
    const water = fixes.getByRole('listitem', { name: 'water tap to garden tap' });
    await water.getByRole('button', { name: 'Change' }).click();
    await water.getByLabel('Change the fix').fill('standpipe');
    await water.getByRole('button', { name: 'Accept' }).click();
    await expect(tapLine).toContainText('Next, the standpipe by that gate.');

    // Accept all: only the flagged lines, with what did not change still listed, and one Undo
    await fixes.getByRole('listitem', { name: 'benches to seats' }).first().getByRole('button', { name: 'Accept all 3' }).click();
    await expect(transcript.locator('#line-line-01')).toContainText('First up, the seats.');
    await expect(transcript.locator('#line-line-02')).toContainText('two seats then');
    await expect(fixes).toContainText('One line no longer had those words, so it was left as it is.');
    await expect(fixes.getByRole('listitem', { name: 'benches to seats' })).toHaveCount(1);
    await transcript.getByRole('button', { name: 'Undo all' }).click();
    await expect(transcript.locator('#line-line-01')).toContainText('First up, the benches.');
    await expect(transcript.locator('#line-line-02')).toContainText('two benches then');
    await expect(transcript.locator('#line-line-02')).not.toContainText('Edited');

    await fixes.getByRole('listitem', { name: 'Priya to Pria' }).getByRole('button', { name: 'Skip' }).click();
    await expect(transcript.locator('#line-line-05')).toContainText('Priya, could you');

    await transcript.getByRole('button', { name: 'Undo the change at 12:26' }).click();
    await expect(tapLine).toContainText('the water tap by the gate');
    await expect(tapLine).not.toContainText('Edited');
  });
}

test('edits a line: Enter saves and returns to Edit, Escape keeps it, leaving the field saves, typing in an IME is left alone', async ({ page }) => {
  await mockCore(page);
  await page.goto(`/meeting/?id=${POND}`);
  const transcript = page.getByRole('region', { name: 'Transcript' });
  const first = transcript.locator('#line-line-00');
  const editButton = transcript.getByRole('button', { name: 'Edit the line at 0:00' });
  const field = transcript.getByLabel('Edit line');
  await first.hover();
  await editButton.click();
  await field.fill('Right, shall we begin?');
  await field.press('Escape');
  await expect(first).toContainText('shall we get started');
  await expect(editButton).toBeFocused();

  await editButton.click();
  await field.fill('Right, shall we begin?');
  // Enter while an input method is still composing a word does not save
  await field.evaluate((el) => el.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, isComposing: true })));
  await expect(field).toBeVisible();
  await field.press('Enter');
  await expect(first).toContainText('Right, shall we begin?');
  await expect(first.getByText('Edited')).toHaveAttribute('title', /First: Right, shall we get started/);
  await expect(editButton).toBeFocused();

  // Clicking elsewhere keeps what was typed
  await editButton.click();
  await field.fill('Right, let us begin.');
  await page.getByRole('heading', { level: 1 }).click();
  await expect(first).toContainText('Right, let us begin.');
});

test('one line can be given to another speaker', async ({ page }) => {
  await mockCore(page);
  await page.goto(`/meeting/?id=${POND}`);
  const transcript = page.getByRole('region', { name: 'Transcript' });
  await transcript.getByRole('button', { name: 'Change who said the line at 0:00' }).click();
  await transcript.getByLabel('Speaker of the line at 0:00').selectOption({ label: 'Priya' });
  await expect(transcript.locator('#line-line-00 .who')).toHaveText('Priya');
  await expect(transcript.locator('#line-line-01 .who')).toHaveText('Priya');
});

test('Me and Others are not named in the legend; closing Ask ends its answer', async ({ page }) => {
  await mockCore(page);
  await page.goto('/meeting/?id=meeting-planting-plan');
  const timeline = page.getByRole('region', { name: 'Who spoke when' });
  await expect(timeline.getByRole('button', { name: 'Name Lou' })).toBeVisible();
  await expect(timeline.getByRole('button', { name: /Name (Microphone|System)/ })).toHaveCount(0);
  await expect(timeline.locator('.legend')).toContainText('Microphone');

  await page.getByRole('button', { name: 'Ask about this meeting' }).click();
  const box = page.getByRole('region', { name: 'Ask about this meeting' });
  await box.getByLabel('Ask about this meeting').fill('What did we plant?');
  await box.getByRole('button', { name: 'Ask', exact: true }).click();
  await box.getByRole('button', { name: 'Close Ask' }).click();
  const cancelled = await page.evaluate(() => (window as unknown as { __ask: { cancelled: unknown[] } }).__ask.cancelled);
  expect(cancelled).toHaveLength(1);
});

for (const scheme of ['light', 'dark'] as const) {
  test(`names a speaker from the band's legend, then finds them under People (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await mockCore(page);
    await page.goto('/meeting/?id=meeting-heron');
    const timeline = page.getByRole('region', { name: 'Who spoke when' });
    await timeline.getByRole('button', { name: 'Name Speaker 1' }).click();
    const form = timeline.getByRole('form', { name: 'Name Speaker 1' });
    await form.getByLabel('Who is Speaker 1?').fill('Dana Reed');
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae3b-speaker-${scheme}.png` });
    await form.getByRole('button', { name: 'Save' }).click();
    await expect(timeline.getByRole('button', { name: 'Name Dana Reed' })).toBeVisible();
    await expect(page.getByRole('region', { name: 'Transcript' }).locator('.who').first()).toHaveText('Dana Reed');

    await page.getByRole('navigation', { name: 'Library' }).getByRole('link', { name: 'People' }).click();
    await expect(page.getByRole('heading', { level: 1, name: 'People' })).toBeVisible();
    const list = page.getByRole('list', { name: 'People' });
    await expect(list.getByRole('button')).toHaveText([/Dana Reed/, /Lou/, /Priya/, /Sam/]);
    await page.getByLabel('Sort by').selectOption('most');
    await expect(list.getByRole('button').first()).toContainText('Lou');
    await expect(list.getByRole('button').first()).toContainText('2 meetings');
    await page.getByLabel('Search people').fill('pri');
    await expect(list.getByRole('button')).toHaveText([/Priya/]);
    await page.getByLabel('Search people').fill('');
    await list.getByRole('button', { name: /Lou/ }).click();
    await expect(page.getByRole('list', { name: 'Meetings with Lou' }).getByRole('link')).toHaveText(['Pond committee', 'Planting plan']);
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae3b-people-${scheme}.png` });
  });
}

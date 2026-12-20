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
  await send(page, '__ask', { ask_id: asked[1].askId, state: 'failed', message: 'Claude needs an API key. Add one on the Models page.' });
  await expect(box.getByRole('alert')).toHaveText('Claude needs an API key. Add one on the Models page.');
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
      text: 'The tap by the gate came up at the pond committee [M1 15:03], where Priya took it on [M1]. Nothing in [M3].',
      sources: [{ n: 1, meeting_id: POND, title: 'Pond committee', created_at: '2026-11-12T10:00:00.000Z' }],
    });
    await expect(box.getByRole('button', { name: 'M1 Pond committee' })).toBeVisible();
    // A label the answer was not given stays plain
    await expect(box).toContainText('[M3]');
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae3b-ask-across-${scheme}.png` });
    await box.getByRole('button', { name: 'Open Pond committee at 15:03' }).click();
    await expect(page).toHaveURL(/meeting\/\?id=meeting-pond-committee&t=903/);
    await expect(lit(page)).toContainText('could you arrange the repair');
  });
}

for (const scheme of ['light', 'dark'] as const) {
  test(`checks the transcript: accept one fix, accept all of a kind, skip, and undo (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await mockCore(page);
    await page.goto(`/meeting/?id=${POND}`);
    const transcript = page.getByRole('region', { name: 'Transcript' });
    await transcript.getByRole('button', { name: 'Check transcript' }).click();
    expect(await calls(page, '__check')).toEqual([POND]);
    await send(page, '__check', { meeting_id: POND, state: 'reading', part: 1, parts: 2 });
    await expect(transcript.getByRole('status')).toHaveText('Checking part 1 of 2');
    const line = (id: string, start: number, text: string, find: string, replace: string, reason: string) => ({ line_id: id, start, line_text: text, find, replace, reason });
    await send(page, '__check', {
      meeting_id: POND,
      state: 'done',
      suggestions: [
        line('line-03', 746, "Next, the water tap by the gate. It's still leaking, so we should get it fixed.", 'water tap', 'garden tap', 'the gate tap is a garden tap'),
        line('line-01', 134, 'First up, the benches. I think two would be a good number, placed by the pond.', 'benches', 'seats', 'the club calls them seats'),
        line('line-02', 337, "Agreed. Let's go with two benches then.", 'benches', 'seats', 'the club calls them seats'),
        line('line-05', 903, "I can't do it myself, so Priya, could you arrange the repair?", 'Priya', 'Pria', 'a guess'),
      ],
    });
    const fixes = transcript.getByRole('region', { name: 'Suggested fixes' });
    await expect(fixes).toContainText('4 suggested fixes. Nothing changes until you accept.');
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae3b-check-${scheme}.png` });

    await fixes.getByRole('listitem', { name: 'water tap to garden tap' }).getByRole('button', { name: 'Accept' }).click();
    const tapLine = transcript.locator('#line-line-03');
    await expect(tapLine).toContainText('the garden tap by the gate');
    await expect(tapLine).toContainText('Edited');

    await fixes.getByRole('listitem', { name: 'benches to seats' }).first().getByRole('button', { name: 'Accept all 2' }).click();
    await expect(transcript.locator('#line-line-01')).toContainText('First up, the seats.');
    await expect(transcript.locator('#line-line-02')).toContainText('two seats then');
    await expect(fixes.getByRole('listitem')).toHaveCount(1);

    await fixes.getByRole('button', { name: 'Skip' }).click();
    await expect(transcript.locator('#line-line-05')).toContainText('Priya, could you');
    await expect(fixes).toContainText('No likely mistakes found.');

    await transcript.getByRole('button', { name: 'Undo the change at 12:26' }).click();
    await expect(tapLine).toContainText('the water tap by the gate');
    await expect(tapLine).not.toContainText('Edited');
  });
}

test('edits a line: Enter saves, Escape leaves it as it was', async ({ page }) => {
  await mockCore(page);
  await page.goto(`/meeting/?id=${POND}`);
  const transcript = page.getByRole('region', { name: 'Transcript' });
  const first = transcript.locator('#line-line-00');
  await first.hover();
  await transcript.getByRole('button', { name: 'Edit the line at 0:00' }).click();
  await transcript.getByLabel('Edit line').fill('Right, shall we begin?');
  await transcript.getByLabel('Edit line').press('Escape');
  await expect(first).toContainText('shall we get started');
  await first.hover();
  await transcript.getByRole('button', { name: 'Edit the line at 0:00' }).click();
  await transcript.getByLabel('Edit line').fill('Right, shall we begin?');
  await transcript.getByLabel('Edit line').press('Enter');
  await expect(first).toContainText('Right, shall we begin?');
  await expect(first.getByText('Edited')).toHaveAttribute('title', /First: Right, shall we get started/);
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

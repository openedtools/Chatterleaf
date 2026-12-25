import { expect, test, type Page } from '@playwright/test';
import { mockMore, moreCalls } from './mock-ae5b';
import { mockCore } from './mock-core';
import { mockPeople } from './mock-people';

// What is typed in a note is never lost or doubled when saves are slow or fail.

const POND = 'meeting-pond-committee';
type Held = { hold: string | null; fail: string | null; go: () => void };

/** Lets a test hold one command until `go()`, or make it fail */
async function gate(page: Page) {
  await page.evaluate(() => {
    const inside = (window as unknown as { __TAURI_INTERNALS__: { invoke: (cmd: string, ...rest: unknown[]) => Promise<unknown> } }).__TAURI_INTERNALS__;
    const real = inside.invoke;
    const held: Held = { hold: null, fail: null, go: () => {} };
    (window as unknown as { __held: Held }).__held = held;
    inside.invoke = async (cmd, ...rest) => {
      if (held.fail === cmd) throw 'The notes could not be saved just now.';
      if (held.hold === cmd) {
        held.hold = null;
        const wait = new Promise<void>((r) => (held.go = r));
        const answer = await real(cmd, ...rest);
        await wait;
        return answer;
      }
      return real(cmd, ...rest);
    };
  });
}
const set = (page: Page, change: { hold?: string | null; fail?: string | null }) => page.evaluate((c) => void Object.assign((window as unknown as { __held: Held }).__held, c), change);
const go = (page: Page) => page.evaluate(() => (window as unknown as { __held: Held }).__held.go());
const saves = async (page: Page) => (await moreCalls(page)).filter((c) => c.cmd === 'notes_save').map((c) => c.args as { text: string; was: string });

async function open(page: Page) {
  await mockCore(page);
  await mockMore(page);
  await page.goto(`/meeting/?id=${POND}`);
  const notes = page.getByRole('textbox', { name: 'My notes' });
  await expect(notes).toHaveValue(/Benches: look for sturdy/);
  await gate(page);
  await notes.evaluate((el: HTMLTextAreaElement) => {
    el.focus();
    el.setSelectionRange(el.value.length, el.value.length);
  });
  return notes;
}

async function answer(page: Page) {
  await page.getByRole('button', { name: 'Ask about this meeting' }).click();
  const box = page.getByRole('region', { name: 'Ask about this meeting' });
  await box.getByLabel('Ask about this meeting').fill('Who is fixing the tap?');
  await box.getByRole('button', { name: 'Ask', exact: true }).click();
  const id = await page.evaluate(() => (window as unknown as { __ask: { calls: { askId: string }[] } }).__ask.calls[0].askId);
  await page.evaluate((ask_id) => (window as unknown as { __ask: { emit: (e: unknown) => void } }).__ask.emit({ ask_id, state: 'done', text: 'Priya is.' }), id);
  return box;
}

test('an answer is not added over notes that could not be saved', async ({ page }) => {
  const notes = await open(page);
  const box = await answer(page);
  await set(page, { fail: 'notes_save' });
  await notes.pressSequentially('\nKeep this line');
  await box.getByRole('button', { name: 'Add to note' }).click();
  await expect(box.getByText('Your notes are not saved yet')).toBeVisible();
  await expect(notes).toHaveValue(/Keep this line$/);
  expect((await moreCalls(page)).filter((c) => c.cmd === 'notes_add_answer')).toEqual([]);
});

test('words typed while an answer is added stay, and the answer comes in after them', async ({ page }) => {
  const notes = await open(page);
  const box = await answer(page);
  await set(page, { hold: 'notes_add_answer' });
  await box.getByRole('button', { name: 'Add to note' }).click();
  await expect.poll(async () => (await moreCalls(page)).filter((c) => c.cmd === 'notes_add_answer').length).toBe(1);
  await notes.pressSequentially('\nTyped meanwhile');
  await go(page);
  await expect(notes).toHaveValue(/Typed meanwhile\n[\s\S]*Priya is\.$/);
});

test('leaving while a save is on its way waits for it, so no line is doubled', async ({ page }) => {
  const notes = await open(page);
  await set(page, { hold: 'notes_save' });
  await notes.pressSequentially('\ncall Sa');
  await expect.poll(async () => (await saves(page)).length).toBe(1);
  await notes.pressSequentially('m');
  await page.getByRole('navigation', { name: 'Library' }).getByRole('link', { name: 'Home' }).click();
  await expect(notes).toHaveCount(0);
  // A quit still waits for these words
  expect((await moreCalls(page)).filter((c) => c.cmd === 'notes_pending').at(-1)?.args).toEqual({ pending: true });
  await go(page);
  await expect.poll(async () => (await saves(page)).length).toBe(2);
  const [first, second] = await saves(page);
  expect(second.text).toMatch(/call Sam$/);
  expect(second.was).toBe(first.text);
  await expect.poll(async () => (await moreCalls(page)).filter((c) => c.cmd === 'notes_pending').at(-1)?.args).toEqual({ pending: false });
});

test('ticking what a summary says leaves a tick in a note as it is', async ({ page }) => {
  await page.clock.setFixedTime(new Date('2026-12-01T10:00:00Z'));
  await mockCore(page);
  await mockMore(page);
  await mockPeople(page, { typed: true });
  await page.goto('/promises/');
  await page.getByRole('checkbox', { name: 'Show done' }).check();
  const noted = page.getByRole('checkbox', { name: 'Send the budget' });
  await noted.check();
  await page.getByRole('checkbox', { name: 'Order the pond liner' }).check();
  await expect(noted).toBeChecked();
  await noted.uncheck();
  await page.getByRole('checkbox', { name: 'Order the pond liner' }).uncheck();
  await expect(noted).not.toBeChecked();
});

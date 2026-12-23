import { expect, test, type Page } from '@playwright/test';
import { mockCore } from './mock-core';
import { mockMore } from './mock-ae5b';
import { mockPeople, peopleCalls, type PeopleOptions } from './mock-people';
import { mockAe6 } from './mock-ae6';

// A meeting with typed notes only: who was there, promises and decisions, and where they show.

const SHOTS = process.env.SHOTS_DIR;
const ready = async (page: Page, url: string, options: PeopleOptions = {}) => {
  await page.clock.setFixedTime(new Date('2026-12-01T10:00:00Z'));
  await mockCore(page);
  await mockMore(page);
  await mockPeople(page, options);
  await mockAe6(page);
  await page.goto(url);
};

for (const scheme of ['light', 'dark'] as const) {
  test(`a typed meeting: who was there, a promise, a decision, a name (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await ready(page, '/');
    await page.getByTestId('home').getByRole('button', { name: 'New meeting', exact: true }).click();
    const notes = page.getByRole('textbox', { name: 'My notes' });
    await expect(notes).toBeFocused();

    await page.getByRole('button', { name: 'Who was there?' }).click();
    const who = page.getByRole('combobox', { name: 'Who was there' });
    await who.fill('Priya');
    await who.press('Enter');
    await expect(who).toHaveValue('');
    await who.fill('Lou');
    await who.press('Enter');
    const there = page.getByRole('group', { name: 'Who was there' });
    await expect(there.locator('.who-there-name')).toHaveText([/^Priya/, /^Lou/]);

    await notes.click();
    await page.keyboard.type('Frost is late\nchase the hall contract by Friday');
    await page.getByRole('button', { name: 'Mark this line as a promise' }).click();
    await page.getByRole('menuitem', { name: 'Lou will' }).click();
    await expect(notes).toHaveValue('Frost is late\n- [ ] Lou: chase the hall contract by Friday');
    // The cursor is at the end of the line, ready to go on
    await expect(notes).toBeFocused();
    await page.keyboard.type('\nvisit on 14 January');
    await page.getByRole('button', { name: 'Decision' }).click();
    await expect(notes).toHaveValue(/\n- Decision: visit on 14 January$/);
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/typed-meeting-${scheme}.png` });

    await there.getByRole('button', { name: 'Priya was not there' }).click();
    await expect(there.locator('.who-there-name')).toHaveText([/^Lou/]);

    await page.getByRole('heading', { level: 1 }).getByRole('button').click();
    await page.getByRole('main').getByRole('textbox', { name: /^New name for/ }).fill('Hall visit');
    await page.keyboard.press('Enter');
    await expect(page.getByRole('heading', { level: 1, name: 'Hall visit' })).toBeVisible();
  });

  test(`promises from notes: late first, ticked in the note (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await ready(page, '/promises/', { typed: true });
    const mine = page.getByRole('list', { name: 'What you promised' });
    await expect(mine.getByRole('listitem').first()).toContainText('Send the budgetOverdue since Nov 13');
    await expect(page.getByText('Water the ferns')).toHaveCount(0);
    await expect(page.getByRole('region', { name: 'No one named' })).toContainText('Find a new shed key');
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/typed-promises-${scheme}.png` });
    await page.getByRole('checkbox', { name: 'Send the budget' }).click();
    await expect(page.getByRole('checkbox', { name: 'Send the budget' })).toHaveCount(0);
    expect(await peopleCalls(page, 'note_tick')).toEqual([{ meetingId: 'meeting-pond-committee', line: 'me: Send the budget by Friday', nth: 0, done: true }]);
    await page.getByLabel('Show done').check();
    await expect(page.getByRole('checkbox', { name: 'Water the ferns' })).toBeChecked();
  });
}

test('a tick the note refuses is taken back, and says why', async ({ page }) => {
  await ready(page, '/promises/', { typed: true, tickProblem: 'That line of the notes has changed. Open the meeting to tick it there.' });
  const box = page.getByRole('checkbox', { name: 'Send the budget' });
  await box.click();
  await expect(page.getByRole('alert').filter({ hasText: 'has changed' })).toBeVisible();
  await expect(box).not.toBeChecked();
});

test('before you meet shows how the last notes began', async ({ page }) => {
  await ready(page, '/promises/?view=before&with=person-lou', { typed: true });
  await expect(page.getByRole('heading', { name: 'From your notes last time' })).toBeVisible();
  await expect(page.getByText('Frost is late this year')).toBeVisible();
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/typed-before.png` });
});

test('names and a title are kept by going elsewhere, and several names are several people', async ({ page }) => {
  await ready(page, '/');
  await expect(page.getByTestId('home').getByRole('button', { name: 'New meeting', exact: true })).toBeVisible();
  await page.keyboard.press(process.platform === 'darwin' ? 'Meta+n' : 'Control+n');
  const notes = page.getByRole('textbox', { name: 'My notes' });
  await expect(notes).toBeFocused();
  await page.getByRole('button', { name: 'Who was there?' }).click();
  await page.getByRole('combobox', { name: 'Who was there' }).fill('Priya, Tom');
  await notes.click();
  const there = page.getByRole('group', { name: 'Who was there' });
  await expect(there.locator('.who-there-name')).toHaveText([/^Priya/, /^Tom/]);

  await page.getByRole('heading', { level: 1 }).getByRole('button').click();
  await page.getByRole('main').getByRole('textbox', { name: /^New name for/ }).fill('Sports day');
  await notes.click();
  await expect(page.getByRole('heading', { level: 1, name: 'Sports day' })).toBeVisible();
  await expect(notes).toBeFocused();
});

test('a mark is undone, taken off again, and offered for a plain sentence', async ({ page }) => {
  await ready(page, '/');
  await page.getByTestId('home').getByRole('button', { name: 'New meeting', exact: true }).click();
  const notes = page.getByRole('textbox', { name: 'My notes' });
  await page.getByRole('button', { name: 'Who was there?' }).click();
  await page.getByRole('combobox', { name: 'Who was there' }).fill('Tom');
  await page.keyboard.press('Enter');
  await expect(page.locator('.who-there-name')).toHaveCount(1);
  await page.keyboard.press('Escape');
  await expect(notes).toBeFocused();
  await page.keyboard.type('two benches');
  const decision = page.getByRole('button', { name: 'Decision' });
  await decision.click();
  await expect(notes).toHaveValue('- Decision: two benches');
  await page.keyboard.press('ControlOrMeta+z');
  await expect(notes).toHaveValue('two benches');
  await decision.click();
  await decision.click();
  await expect(notes).toHaveValue('two benches');

  await page.keyboard.type('\nTom to ring the Hales by thurs\n');
  await expect(page.getByText('sounds like a promise')).toBeVisible();
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/typed-sounds.png` });
  await page.getByRole('button', { name: 'Keep it as one' }).click();
  await expect(notes).toHaveValue('two benches\n- [ ] Tom: ring the Hales by thurs\n');
  await expect(page.getByText('sounds like a promise')).toHaveCount(0);

  await page.keyboard.press('ControlOrMeta+End');
  await page.keyboard.press('ControlOrMeta+ArrowDown');
  await page.keyboard.type('bring tea');
  await page.getByRole('button', { name: 'Mark this line as a promise' }).click();
  await page.getByRole('menuitem', { name: 'Someone else will' }).click();
  await expect.poll(() => notes.evaluate((el: HTMLTextAreaElement) => el.value.slice(el.selectionStart, el.selectionEnd))).toBe('Name');
  await page.keyboard.type('Sam');
  await expect(notes).toHaveValue(/- \[ \] Sam: bring tea$/);
  // The list tells it apart by how its notes begin
  await expect(page.getByRole('link', { name: /^two benches/ })).toBeVisible();
});

test('the marks stay in sight under long notes', async ({ page }) => {
  await ready(page, '/');
  await page.getByTestId('home').getByRole('button', { name: 'New meeting', exact: true }).click();
  const notes = page.getByRole('textbox', { name: 'My notes' });
  await notes.fill(Array.from({ length: 40 }, (_, i) => `line ${i}`).join('\n'));
  await page.getByRole('heading', { name: 'My notes' }).scrollIntoViewIfNeeded();
  await expect(page.getByRole('button', { name: 'Decision' })).toBeInViewport();
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/typed-long.png` });
});

test('before you meet two people says whose each promise is, and starts the meeting with them', async ({ page }) => {
  await ready(page, '/promises/?view=before&with=person-lou,person-priya', { typed: true });
  const sheet = page.getByRole('region', { name: /^Before you meet/ }).last();
  await expect(page.getByRole('list', { name: 'What they promised' })).toContainText('Lou');
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/typed-before-two.png` });
  await sheet.getByRole('button', { name: 'Start the meeting' }).click();
  await expect(page.getByRole('textbox', { name: 'My notes' })).toBeFocused();
  await expect(page.locator('.who-there-name')).toHaveCount(2);
});

test('names typed fast are all kept, and a name being typed is kept by the new meeting keys', async ({ page }) => {
  await ready(page, '/');
  await page.getByTestId('home').getByRole('button', { name: 'New meeting', exact: true }).click();
  await page.getByRole('button', { name: 'Who was there?' }).click();
  await page.keyboard.type('Priya\nLou\nTom');
  await page.getByRole('textbox', { name: 'My notes' }).click();
  await expect(page.locator('.who-there-name')).toHaveText([/^Priya/, /^Lou/, /^Tom/]);
  await expect(page.getByRole('textbox', { name: 'My notes' })).toBeFocused();

  await page.getByRole('heading', { level: 1 }).getByRole('button').click();
  await page.keyboard.type('Sports day');
  // The form's own button does not close it
  await page.keyboard.press('Tab');
  await expect(page.getByRole('main').getByRole('button', { name: 'Suggest a name' })).toBeFocused();
  await page.keyboard.press('Shift+Tab');
  await page.keyboard.press(process.platform === 'darwin' ? 'Meta+n' : 'Control+n');
  await expect(page.getByRole('link', { name: /^Sports day/ })).toBeVisible();
  await expect(page.getByRole('heading', { level: 1, name: /^Meeting, / })).toBeVisible();
});

for (const scheme of ['light', 'dark'] as const) {
  test(`promises in the notes are real tick boxes (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await ready(page, '/');
    await page.getByTestId('home').getByRole('button', { name: 'New meeting', exact: true }).click();
    const notes = page.getByRole('textbox', { name: 'My notes' });
    const long = 'Lou: chase the hall contract and ask whether the tables, the chairs and the long benches from last year are still in the shed behind the hall';
    await notes.pressSequentially(`Frost is late\n- [ ] me: send the budget\n- [ ] ${long}\n- [x] Priya: ring the plumber`);
    const boxes = page.locator('.note-box input');
    await expect(boxes).toHaveCount(3);
    await expect(page.getByRole('checkbox', { name: 'Priya: ring the plumber' })).toBeChecked();

    // Each box lies on its own line: the unseen words are as tall as the page's own, also when a line wraps
    const heights = await page.locator('.notes-paper').evaluate((paper) => {
      const area = paper.querySelector('textarea')!;
      const last = [...paper.querySelectorAll('.note-boxes > span')].pop()!;
      const was = area.style.cssText;
      area.style.minHeight = '0';
      area.style.height = '0';
      const typed = area.scrollHeight;
      area.style.cssText = was;
      return { typed, laid: last.getBoundingClientRect().bottom - paper.getBoundingClientRect().top };
    });
    expect(Math.abs(heights.typed - heights.laid)).toBeLessThan(12);
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/ticks-${scheme}.png` });

    // Ticked while typing: the text says so, and the next key lands where the cursor was
    await page.getByRole('checkbox', { name: 'me: send the budget' }).click();
    await expect(notes).toHaveValue(/- \[x\] me: send the budget/);
    await expect(notes).toBeFocused();
    await page.keyboard.type('!');
    await expect(notes).toHaveValue(/ring the plumber!$/);
    await page.keyboard.press('ControlOrMeta+z');
    await page.keyboard.press('ControlOrMeta+z');
    await expect(page.getByRole('checkbox', { name: 'me: send the budget' })).not.toBeChecked();

    // By keyboard too, which stays on the box
    const first = page.getByRole('checkbox', { name: 'me: send the budget' });
    await first.focus();
    await page.keyboard.press('Space');
    await expect(first).toBeChecked();
    await expect(first).toBeFocused();
  });
}

test('the cursor never lands inside a box, and Backspace takes the box off', async ({ page }) => {
  await ready(page, '/');
  await page.getByTestId('home').getByRole('button', { name: 'New meeting', exact: true }).click();
  const notes = page.getByRole('textbox', { name: 'My notes' });
  await notes.pressSequentially('one\n- [ ] two');
  const at = () => notes.evaluate((el: HTMLTextAreaElement) => el.selectionStart);
  for (let i = 0; i < 3; i += 1) await page.keyboard.press('ArrowLeft');
  await expect.poll(at).toBe(10);
  await page.keyboard.press('ArrowLeft');
  await expect.poll(at).toBe(3);
  await page.keyboard.press('ArrowRight');
  await expect.poll(at).toBe(10);
  await page.keyboard.press('Enter');
  await expect(notes).toHaveValue('one\n\n- [ ] two');
  await page.keyboard.press('Backspace');
  await expect(notes).toHaveValue('one\n\ntwo');
  await expect(page.locator('.note-box')).toHaveCount(0);
  await page.keyboard.press('ControlOrMeta+z');
  await expect(notes).toHaveValue('one\n\n- [ ] two');
});

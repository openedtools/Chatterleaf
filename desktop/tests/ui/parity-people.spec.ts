import { expect, test, type Page } from '@playwright/test';
import { mockCore } from './mock-core';
import { mockMore } from './mock-ae5b';
import { mockPeople, peopleCalls, topicsEvent, type PeopleOptions } from './mock-people';

// Parity, People: a person's name, removal, words and links; topics; empty pages.

const SHOTS = process.env.SHOTS_DIR;
const ready = async (page: Page, options: PeopleOptions = {}, url = '/people/?id=person-lou') => {
  await mockCore(page);
  await mockMore(page);
  await mockPeople(page, options);
  await page.goto(url);
};
const about = (page: Page, name: string) => page.getByRole('group', { name: `About ${name}`, exact: true });

for (const scheme of ['light', 'dark'] as const) {
  test(`a person's links lead on (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await ready(page);
    const panel = about(page, 'Lou');
    await expect(panel.getByRole('region', { name: 'Meets most with' })).toContainText('Alex Morgan 3 meetings together');
    const committed = panel.getByRole('region', { name: 'Committed to' });
    await expect(committed).toContainText('Order the pond liner Due Friday');
    await expect(committed.getByRole('link', { name: 'At 5:37 in Pond committee' })).toHaveAttribute('href', '/meeting/?id=meeting-pond-committee&t=337');
    const mentioned = panel.getByRole('region', { name: 'Mentioned in' });
    await expect(mentioned).toContainText('Lou has the key to the shed.');
    await expect(mentioned).toContainText('1 other mention could mean someone else of that name.');
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/person-${scheme}.png` });
    if (SHOTS) await panel.screenshot({ path: `${SHOTS}/person-panel-${scheme}.png` });
    await panel.getByRole('region', { name: 'Meets most with' }).getByRole('link', { name: 'Priya' }).click();
    await expect(about(page, 'Priya')).toBeVisible();
    await expect(panel).toHaveCount(0);
  });
}

test('Talks about opens the topic', async ({ page }) => {
  await ready(page);
  const topic = about(page, 'Lou').getByRole('region', { name: 'Talks about' }).getByRole('link', { name: 'Seed swap, 2 meetings' });
  await expect(topic).toHaveText('Seed swap · 2');
  await topic.click();
  await expect(about(page, 'Seed swap')).toBeVisible();
});

test('renaming a person, and a name already taken', async ({ page }) => {
  await ready(page);
  const panel = about(page, 'Lou');
  await panel.getByRole('button', { name: 'Rename' }).click();
  const field = panel.getByLabel('New name for Lou');
  await expect(field).toBeFocused();
  await field.fill('Priya');
  await field.press('Enter');
  await expect(panel.getByRole('alert')).toContainText('There is already someone called Priya.');
  await field.press('Escape');
  await expect(panel.getByRole('button', { name: 'Rename' })).toBeFocused();
  await panel.getByRole('button', { name: 'Rename' }).click();
  await field.fill('Lou Bramble');
  await field.press('Enter');
  await expect(about(page, 'Lou Bramble').getByText('Now called Lou Bramble.')).toBeVisible();
  await expect(page.getByRole('list', { name: 'People', exact: true }).getByRole('button', { name: /^Lou Bramble/ })).toBeVisible();
  await expect(about(page, 'Lou Bramble').getByRole('button', { name: 'Rename' })).toBeFocused();
});

test('removing a person asks first', async ({ page }) => {
  await ready(page);
  const panel = about(page, 'Lou');
  await panel.getByRole('button', { name: 'Remove from People' }).click();
  await expect(panel.getByText(/The voice remembered for them is forgotten.*What was said stays\./)).toBeVisible();
  // The Enter that asked cannot answer
  await page.keyboard.press('Enter');
  await panel.getByRole('button', { name: 'Keep them' }).click();
  expect(await peopleCalls(page, 'person_remove')).toEqual([]);
  await expect(panel.getByRole('button', { name: 'Remove from People' })).toBeFocused();
  await panel.getByRole('button', { name: 'Remove from People' }).click();
  await panel.getByRole('button', { name: 'Remove person' }).click();
  await expect(page.getByText('Removed Lou from 2 meetings.')).toBeVisible();
  await expect(page.getByRole('button', { name: /^Lou/ })).toHaveCount(0);
  await expect(page.getByLabel('Search people')).toBeFocused();
});

test('everything they said can be searched', async ({ page }) => {
  await ready(page);
  const said = about(page, 'Lou').getByRole('region', { name: 'What Lou said' });
  const field = said.getByLabel('Search what Lou said');
  const word = await said.locator('.person-said-meeting p').first().evaluate((el) => el.textContent!.replace(/^\S+\s+/, '').split(/\s+/).find((x) => /^[a-z]{4,}$/i.test(x))!);
  await field.fill(word.toUpperCase());
  await expect(said.getByRole('status')).toHaveText(/^\d+ lines?$/);
  await expect(said.locator('mark').first()).toHaveText(new RegExp(word, 'i'));
  expect((await peopleCalls(page, 'person_said')).at(-1)).toEqual({ personId: 'person-lou', query: word.toUpperCase() });
  await field.fill('zeppelin');
  await expect(said.getByText('They have not said “zeppelin”.')).toBeVisible();
  await field.fill('');
  await expect(said.locator('.person-said-meeting').first()).toBeVisible();
});

for (const scheme of ['light', 'dark'] as const) {
  test(`topics are listed, and say who finds them (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await ready(page, {}, '/people/?view=topics&topic=Seed%20swap');
    await expect(about(page, 'Seed swap').getByRole('list').getByRole('link')).toHaveText(['Pond committee', 'Planting plan']);
    await expect(page.getByText('2 meetings here have not been looked at for topics yet.')).toBeVisible();
    // No model chosen: nothing can be asked, and the way to choose is there
    await expect(page.getByRole('button', { name: 'Find topics' })).toBeDisabled();
    await expect(page.getByRole('link', { name: 'Choose one in Settings, Summaries' })).toBeVisible();
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/topics-${scheme}.png`, fullPage: true });
  });
}

const choose = (page: Page, provider: string) =>
  page.addInitScript((id) => {
    const t = (window as unknown as { __TAURI_INTERNALS__: { invoke: (c: string, a: unknown) => Promise<unknown> } }).__TAURI_INTERNALS__;
    void t.invoke('ai_choose', { choice: { provider: id } });
  }, provider);

test('Find topics, Stop, and Look again', async ({ page }) => {
  await mockCore(page);
  await mockMore(page);
  await mockPeople(page, { holdFind: true });
  await choose(page, 'claude');
  await page.goto('/people/?view=topics');
  await expect(page.getByText(/Claude \(.*\) finds them.*only when you press Find topics\. It is not on this computer: the whole transcript of each meeting is sent to it\./)).toBeVisible();
  expect(await peopleCalls(page, 'topics_find')).toEqual([]);
  await page.getByRole('button', { name: 'Find topics' }).click();
  await expect(page.getByText('Reading meeting 1 of 2')).toBeVisible();
  await topicsEvent(page, { state: 'looking', looked: 1, of: 2 });
  await expect(page.getByText('Reading meeting 2 of 2')).toBeVisible();
  await page.getByRole('button', { name: 'Stop' }).click();
  await expect(page.getByText('Stopping…')).toBeVisible();
  expect(await peopleCalls(page, 'topics_stop')).toHaveLength(1);
  await topicsEvent(page, { state: 'stopped', looked: 1, of: 2 });
  await expect(page.getByText('Stopped after 1 meeting. What was found is kept.')).toBeVisible();
  await expect(page.getByText('Every meeting here with a transcript has been looked at.')).toBeVisible();

  const again = page.getByRole('button', { name: 'Look again' });
  await again.click();
  const ask = page.getByRole('group', { name: /^Ask about all 5 meetings here again\?.*Those you renamed stay/ });
  await ask.getByRole('button', { name: 'Not now' }).click();
  await expect(again).toBeFocused();
  await again.click();
  await ask.getByRole('button', { name: 'Look again' }).click();
  await expect(page.getByText('Reading meeting 1 of 5')).toBeVisible();
  expect((await peopleCalls(page, 'topics_find')).map((a) => a.again)).toEqual([false, true]);
  await topicsEvent(page, { state: 'failed', looked: 0, of: 5, message: 'Claude did not answer.' });
  await expect(page.getByText('Claude did not answer.')).toBeVisible();
  await expect(again).toBeFocused();
});

test('renaming a topic, joining two, and one outside the filters', async ({ page }) => {
  await ready(page, {}, '/people/?view=topics&topic=Pond%20liner');
  await about(page, 'Pond liner').getByRole('button', { name: 'Rename' }).click();
  await page.getByLabel('New name for Pond liner').fill('Pond lining');
  await page.keyboard.press('Enter');
  await expect(page.getByText('Renamed in 1 meeting.')).toBeVisible();
  await expect(about(page, 'Pond lining')).toContainText('You named this one');

  // Joining asks, and the Enter that asked does not answer
  await about(page, 'Pond lining').getByRole('button', { name: 'Rename' }).click();
  await page.getByLabel('New name for Pond lining').fill('seed swap');
  await page.keyboard.press('Enter');
  const join = page.getByRole('group', { name: /“Seed swap” is already a topic, in 2 meetings\. Make the two one\?/ });
  await expect(join).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(join).toBeVisible();
  expect(await peopleCalls(page, 'topic_rename')).toHaveLength(1);
  await page.keyboard.press('Escape');
  await expect(about(page, 'Pond lining').getByRole('button', { name: 'Rename' })).toBeFocused();

  // Seed swap reaches a meeting outside November
  await page.getByLabel('From').fill('2026-11-01');
  await expect(page.getByRole('button', { name: /Summer show/ })).toHaveCount(0);
  await page.getByRole('button', { name: /Seed swap/ }).click();
  await about(page, 'Seed swap').getByRole('button', { name: 'Rename' }).click();
  await page.getByLabel('New name for Seed swap').fill('Seed fair');
  await page.keyboard.press('Enter');
  const wide = page.getByRole('group', { name: 'Rename “Seed swap” in 2 meetings, including 1 meeting outside these filters?' });
  await wide.getByRole('button', { name: 'Rename' }).click();
  await expect(about(page, 'Seed fair')).toBeVisible();
});

test('removing a topic says how many meetings', async ({ page }) => {
  await ready(page, {}, '/people/?view=topics&topic=Seed%20swap');
  await about(page, 'Seed swap').getByRole('button', { name: 'Remove' }).click();
  const ask = page.getByRole('group', { name: /^Remove “Seed swap” from 2 meetings\?/ });
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/topic-remove.png` });
  await ask.getByRole('button', { name: 'Keep it' }).click();
  await expect(about(page, 'Seed swap').getByRole('button', { name: 'Remove' })).toBeFocused();
  await about(page, 'Seed swap').getByRole('button', { name: 'Remove' }).click();
  await ask.getByRole('button', { name: 'Remove topic' }).click();
  await expect(page.getByText('Removed “Seed swap” from 2 meetings.')).toBeVisible();
  await expect(page.getByRole('button', { name: /Seed swap/ })).toHaveCount(0);
});

for (const scheme of ['light', 'dark'] as const) {
  test(`empty pages show a still paper scrap (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await ready(page, { empty: true }, '/people/');
    const scrap = page.locator('.people [data-paper-scrap]');
    await expect(page.getByText('Nobody has been named yet.')).toBeVisible();
    await expect(scrap).toBeVisible();
    // Still: nothing in it moves, and it is not read out
    await expect(scrap).toHaveAttribute('aria-hidden', 'true');
    expect(await scrap.evaluate((el) => el.getAnimations({ subtree: true }).length)).toBe(0);
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/empty-people-${scheme}.png` });
    for (const [view, words] of [['map', 'No meetings fit.'], ['table', 'No meetings fit.'], ['topics', 'No topics in these meetings yet.']]) {
      await page.goto(`/people/?view=${view}`);
      await expect(page.getByText(words)).toBeVisible();
      await expect(scrap).toBeVisible();
    }
    // An empty folder in the sidebar
    await page.getByRole('navigation', { name: 'Library' }).getByRole('button', { name: /^Neighbourhood/ }).click();
    await expect(page.locator('.sidebar [data-paper-scrap]')).toBeVisible();
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/empty-topics-${scheme}.png` });
  });
}

import { expect, test, type Page } from '@playwright/test';
import { mockCore } from './mock-core';
import { copied, mockMore, type MoreOptions } from './mock-ae5b';
import { mockAe6 } from './mock-ae6';
import { mockSummaries, type SummariesOptions } from './mock-summaries';

// Parity with the earlier app for summaries, their models and names: a summary of one's own,
// copying, the question before writing over it, the language, summaries after a recording, the
// built-in models' downloads, Ollama's models, a server's settings and test, costs, the guide to
// this computer, name suggestions and the name format.

const SHOTS = process.env.SHOTS_DIR;
const POND = 'meeting-pond-committee';
const HERON = 'meeting-heron';
const LILY = 'meeting-lily-pads';

type Call = { cmd: string; args: Record<string, unknown> };
const calls = (page: Page, cmd: string) => page.evaluate((cmd) => (window as unknown as { __sum: { calls: Call[] } }).__sum.calls.filter((c) => c.cmd === cmd).map((c) => c.args), cmd);
const emit = (page: Page, event: string, payload: unknown) => page.evaluate(([e, p]) => (window as unknown as { __sum: { emit: (e: string, p: unknown) => void } }).__sum.emit(e as string, p), [event, payload]);
const sheet = (page: Page) => page.getByRole('region', { name: 'Summary', exact: true });
const settings = (page: Page) => page.getByRole('region', { name: 'Summaries' });
const option = async (page: Page, name: RegExp | string) => {
  await sheet(page).getByRole('button', { name: 'Summary options' }).click();
  await page.getByRole('menuitem', { name }).click();
};

async function open(page: Page, url: string, options: SummariesOptions = {}, more: MoreOptions = {}) {
  await mockCore(page);
  await mockMore(page, more);
  await mockAe6(page);
  await mockSummaries(page, options);
  await page.goto(url);
}

async function shoot(page: Page, name: string) {
  if (!SHOTS) return;
  for (const scheme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme: scheme });
    await page.screenshot({ path: `${SHOTS}/parity-${name}-${scheme}.png` });
  }
  await page.emulateMedia({ colorScheme: 'light' });
  const size = page.viewportSize()!;
  await page.setViewportSize({ width: 720, height: 480 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), 'no sideways scroll at 720 by 480').toBe(true);
  await page.screenshot({ path: `${SHOTS}/parity-${name}-small.png` });
  await page.setViewportSize(size);
}

test('a summary of my own is pasted in, and is asked about before a model writes over it', async ({ page }) => {
  await open(page, `/meeting/?id=${HERON}`);
  await sheet(page).getByRole('button', { name: 'Paste my own summary' }).click();
  const form = sheet(page).getByRole('form', { name: 'Paste my own summary' });
  const field = form.getByRole('textbox', { name: 'Your summary' });
  await expect(field).toBeFocused();
  await expect(form.getByRole('button', { name: 'Use this summary' })).toBeDisabled();
  await field.fill('## Herons\n\n- They come at dawn.');
  await shoot(page, 'paste');
  await form.getByRole('button', { name: 'Use this summary' }).click();
  await expect(sheet(page).getByRole('heading', { name: 'Herons' })).toBeVisible();
  expect(await calls(page, 'summary_paste')).toEqual([{ meetingId: HERON, markdown: '## Herons\n\n- They come at dawn.' }]);

  await sheet(page).getByRole('button', { name: /^Write again/ }).click();
  const ask = sheet(page).getByRole('group', { name: 'Replace your own summary?' });
  await expect(ask).toContainText('cannot be brought back');
  await expect(ask.getByRole('button', { name: 'Keep mine' })).toBeFocused();
  await shoot(page, 'replace');
  await page.keyboard.press('Enter');
  await expect(ask).toHaveCount(0);
  expect(await calls(page, 'summary_write')).toEqual([]);
  await sheet(page).getByRole('button', { name: /^Write again/ }).click();
  await ask.getByRole('button', { name: 'Replace mine' }).click();
  await expect.poll(() => calls(page, 'summary_write')).toHaveLength(1);
  // Once the model has written one, there is nothing of mine to ask about
  await emit(page, 'summary', { meeting_id: HERON, state: 'done', text: '## Summary\nHerons at dawn.' });
  await sheet(page).getByRole('button', { name: /^Write again/ }).click();
  await expect(ask).toHaveCount(0);
  await expect.poll(() => calls(page, 'summary_write')).toHaveLength(2);
});

test('a pasted summary is still asked about after the meeting is opened again', async ({ page }) => {
  await open(page, `/meeting/?id=${LILY}`, { pasted: [LILY] });
  await sheet(page).getByRole('button', { name: /^Write again/ }).click();
  await expect(sheet(page).getByRole('group', { name: 'Replace your own summary?' })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(sheet(page).getByRole('group', { name: 'Replace your own summary?' })).toHaveCount(0);
});

test('the summary is copied as Markdown', async ({ page }) => {
  await open(page, `/meeting/?id=${LILY}`);
  await option(page, 'Copy summary');
  await expect(page.getByText('Copied the summary (8 words).')).toBeVisible();
  expect(await copied(page)).toEqual(['Counted 42 lily pads on the east side.']);
});

test('the button says when notes are used, and lines from them stand out', async ({ page }) => {
  await open(page, `/meeting/?id=${POND}`);
  await expect(sheet(page).getByRole('button', { name: 'Write again (uses your notes)' })).toBeVisible();
  await expect(sheet(page)).toContainText('The stronger lines come from your notes.');
  const swap = sheet(page).getByRole('listitem').filter({ hasText: 'Organise the seed swap for 8 March' });
  await expect(swap).toHaveAttribute('data-source', 'notes');
  await expect(sheet(page).getByRole('listitem').filter({ hasText: 'Buy two benches' })).toHaveAttribute('data-source', 'added');
  await shoot(page, 'notes');

  // No notes: no mention of them, until some are typed
  await page.goto(`/meeting/?id=${LILY}`);
  const again = sheet(page).getByRole('button', { name: /^Write again/ });
  await expect(again).toHaveText('Write again');
  await expect(sheet(page)).not.toContainText('come from your notes');
  await page.getByRole('textbox', { name: 'My notes' }).fill('Count the west side too.');
  await expect(again).toHaveText('Write again (uses your notes)');
});

test('a meeting with notes only has them tidied', async ({ page }) => {
  await open(page, '/');
  await page.getByRole('navigation', { name: 'Library' }).getByRole('button', { name: 'New meeting', exact: true }).click();
  const notes = page.getByRole('textbox', { name: 'My notes' });
  await expect(notes).toBeFocused();
  await expect(sheet(page)).toHaveCount(0);
  await notes.fill('Order seed trays.\nAsk Lou about the shed.');
  await sheet(page).getByRole('button', { name: 'Tidy my notes' }).click();
  await expect.poll(() => calls(page, 'summary_write')).toHaveLength(1);
});

test('the language: automatic, one meeting its own, and a default for all', async ({ page }) => {
  await open(page, `/meeting/?id=${POND}`);
  await option(page, 'Language: Auto (English)');
  const panel = sheet(page).getByRole('region', { name: 'Summary language' });
  await expect(panel.getByRole('radio', { name: /^Auto/ })).toBeChecked();
  const find = panel.getByRole('searchbox', { name: 'Find a language' });
  await expect(find).toBeFocused();
  await shoot(page, 'language');
  await find.fill('kor');
  await panel.getByRole('radio', { name: 'Korean' }).check();
  await find.fill('');
  await panel.getByRole('button', { name: 'Done' }).click();
  expect(await calls(page, 'summary_set_language')).toEqual([{ meetingId: POND, language: 'ko' }]);
  await sheet(page).getByRole('button', { name: 'Summary options' }).click();
  await expect(page.getByRole('menuitem', { name: 'Language: Korean' })).toBeVisible();

  await page.goto('/settings/?section=summaries');
  await settings(page).getByRole('combobox', { name: 'Language of summaries' }).selectOption('de');
  expect(await page.evaluate(() => localStorage.getItem('summaryLanguageDefault'))).toBe('de');
  await page.goto(`/meeting/?id=${LILY}`);
  await option(page, 'Language: German');
  await expect(panel.getByRole('radio', { name: 'As in Settings: German' })).toBeChecked();
  // The one chosen lately comes first
  await expect(panel.locator('.language-list .choice').first()).toHaveText('Korean');
  await panel.getByRole('button', { name: 'Done' }).click();
  await sheet(page).getByRole('button', { name: /^Write again/ }).click();
  await expect.poll(() => calls(page, 'summary_write')).toEqual([{ meetingId: LILY, templateId: 'standard_meeting', language: 'de' }]);
});

test('two languages in one meeting are said, and a meeting with no folder keeps its choice here', async ({ page }) => {
  await open(page, `/meeting/?id=${POND}`, { found: { [POND]: { found: 'two', code: 'en', other: 'de' } }, noFolder: [POND] });
  await expect(sheet(page)).toContainText('English and German are both spoken here, so the model picks the language.');
  await sheet(page).getByRole('button', { name: 'Choose one' }).click();
  const panel = sheet(page).getByRole('region', { name: 'Summary language' });
  await panel.getByRole('radio', { name: 'German', exact: true }).check();
  await page.keyboard.press('Escape');
  await expect(sheet(page)).not.toContainText('both spoken');
  expect(await page.evaluate((id) => localStorage.getItem(`summaryLanguageFallback:${id}`), POND)).toBe('de');
  await sheet(page).getByRole('button', { name: /^Write again/ }).click();
  await expect.poll(() => calls(page, 'summary_write')).toEqual([{ meetingId: POND, templateId: 'standard_meeting', language: 'de' }]);
});

test('after a recording: a summary by itself only when asked for, and a failure is said', async ({ page }) => {
  await open(page, '/settings/?section=summaries', { waiting: ['meeting-earlier'] });
  const auto = settings(page).getByRole('switch', { name: 'Summarise when a recording ends' });
  await expect(auto).toHaveAttribute('aria-checked', 'false');
  // The window asks when it opens, for recordings that ended while it was closed
  await expect.poll(() => calls(page, 'after_recordings')).toContainEqual({ auto: false, language: null });
  await auto.click();
  expect(await page.evaluate(() => localStorage.getItem('isAutoSummary'))).toBe('true');
  await page.evaluate((id) => (window as unknown as { __sum: { saved: (id: string) => void } }).__sum.saved(id), HERON);
  await expect.poll(() => calls(page, 'after_recordings')).toContainEqual({ auto: true, language: null });
  await emit(page, 'summary', { meeting_id: HERON, state: 'failed', message: 'Ollama stopped answering. Try again.' });
  await expect(page.getByText('The recording has no summary yet. Ollama stopped answering. Try again.')).toBeVisible();
  // A name given by itself shows in the list, whatever page is open
  await emit(page, 'summary', { meeting_id: HERON, state: 'renamed', title: 'Herons at dawn' });
  await expect(page.getByRole('navigation', { name: 'Library' }).getByRole('link', { name: /Herons at dawn/ })).toBeVisible();
});

test('a built-in model is downloaded, stopped, gone on with, chosen and deleted', async ({ page }) => {
  await open(page, '/settings/?section=summaries', { models: { 'qwen3.5:4b': { recommended: true } } });
  const list = settings(page).getByRole('list', { name: 'Built-in models' });
  const best = list.getByRole('listitem', { name: 'Qwen 3.5 4B, best quality' });
  // Nothing chosen and nothing downloaded: the one for this computer comes first
  await expect(list.getByRole('listitem').first()).toContainText('Recommended for this computer.');
  await best.getByRole('button', { name: 'Download' }).click();
  const total = 2614 * 1024 * 1024;
  await emit(page, 'summary-model-download', { model: 'qwen3.5:4b', state: 'downloading', done: total / 4, total, message: null });
  await expect(best.getByRole('status')).toHaveText('Downloading, 25%');
  await best.scrollIntoViewIfNeeded();
  await shoot(page, 'download');
  await best.getByRole('button', { name: 'Cancel' }).click();
  await expect(best.getByRole('status')).toHaveText('Paused at 25%');
  await best.getByRole('button', { name: 'Resume' }).click();
  await emit(page, 'summary-model-download', { model: 'qwen3.5:4b', state: 'failed', done: total / 4, total, message: 'Could not reach the download server.' });
  await expect(best).toContainText('Could not reach the download server.');
  await best.getByRole('button', { name: 'Resume' }).click();
  await emit(page, 'summary-model-download', { model: 'qwen3.5:4b', state: 'downloading', done: total, total, message: null });
  await expect(best.getByRole('status')).toHaveText('Checking the file');
  await emit(page, 'summary-model-download', { model: 'qwen3.5:4b', state: 'ready', done: total, total, message: null });
  await expect(best.getByRole('status')).toHaveText('Downloaded');
  await best.getByRole('button', { name: 'Use' }).click();
  await expect(best.getByRole('status')).toHaveText('In use');
  await expect(settings(page).getByRole('combobox', { name: 'Model', exact: true })).toHaveValue('qwen3.5:4b');
  await best.getByRole('button', { name: 'Delete' }).click();
  await expect(best).toContainText('Delete 2.7 GB?');
  await best.getByRole('button', { name: 'Delete' }).click();
  await expect(best.getByRole('status')).toHaveText('Not downloaded');
  expect(await calls(page, 'summary_model_delete')).toEqual([{ model: 'qwen3.5:4b' }]);
});

test('the model is changed from the meeting, and from a summary that failed', async ({ page }) => {
  await open(page, `/meeting/?id=${POND}`);
  await option(page, 'Change the model');
  const panel = sheet(page).getByRole('region', { name: 'Summary model' });
  await panel.getByRole('radio', { name: /Built-in model/ }).check();
  await expect(panel.getByRole('list', { name: 'Built-in models' })).toBeVisible();
  await shoot(page, 'model');
  await panel.getByRole('button', { name: 'Done' }).click();
  await expect(panel).toHaveCount(0);
  await emit(page, 'summary', { meeting_id: POND, state: 'failed', message: 'Choose a model for Ollama in Settings, Summaries.' });
  await sheet(page).getByRole('button', { name: 'Change the model' }).click();
  await panel.getByRole('button', { name: 'cloud services allowed' }).click();
  await expect(page).toHaveURL(/section=privacy/);
});

test('Ollama gets and deletes models', async ({ page }) => {
  await open(page, '/settings/?section=summaries');
  await settings(page).getByRole('radio', { name: /Ollama/ }).check();
  await settings(page).getByRole('textbox', { name: 'Get a model' }).fill('tinyllama');
  await settings(page).getByRole('button', { name: 'Download', exact: true }).click();
  await expect(settings(page)).toContainText('Ollama is looking for tinyllama');
  await emit(page, 'ollama-download', { model: 'tinyllama', state: 'downloading', done: 300_000_000, total: 600_000_000, message: null });
  await expect(settings(page)).toContainText('Ollama is downloading tinyllama, 50% of this part');
  await settings(page).getByRole('button', { name: 'Cancel' }).click();
  await expect(settings(page)).toContainText('Stopped.');
  await settings(page).getByRole('button', { name: 'Show downloaded' }).click();
  const list = settings(page).getByRole('list', { name: 'Models in Ollama' });
  await expect(list.getByRole('listitem')).toHaveCount(2);
  await list.getByRole('button', { name: 'Delete qwen2.5:latest' }).click();
  await expect(list).toContainText('Delete it from Ollama?');
  await list.scrollIntoViewIfNeeded();
  await shoot(page, 'ollama');
  await list.getByRole('button', { name: 'Delete', exact: true }).click();
  await expect(list.getByRole('listitem')).toHaveCount(1);
  expect(await calls(page, 'ollama_delete')).toEqual([{ model: 'qwen2.5:latest' }]);
  // Got: chosen, as nothing was
  await emit(page, 'ollama-download', { model: 'tinyllama', state: 'ready', done: 0, total: 0, message: null });
  await expect.poll(async () => (await calls(page, 'ai_choose')).at(-1)?.choice).toMatchObject({ provider: 'ollama', model: 'tinyllama' });
});

test('a server keeps its finer settings and is tested', async ({ page }) => {
  await open(page, '/settings/?section=summaries');
  await settings(page).getByRole('radio', { name: /LM Studio or another server/ }).check();
  await settings(page).getByLabel('Model', { exact: true }).fill('garden-7b');
  await settings(page).getByLabel('Longest answer').fill('2000');
  await settings(page).getByLabel('Top P').fill('lots');
  await settings(page).getByRole('button', { name: 'Test connection' }).click();
  await expect(settings(page).getByRole('alert')).toContainText('Top P should be a number');
  expect(await calls(page, 'ai_test')).toEqual([]);
  await settings(page).getByLabel('Top P').fill('0,9');
  await settings(page).getByLabel('Temperature').fill('0.3');
  await settings(page).getByRole('button', { name: 'Test connection' }).click();
  await expect(settings(page)).toContainText('It works: garden-7b answered in 1.2 seconds.');
  expect((await calls(page, 'ai_choose')).at(-1)!.choice).toMatchObject({ model: 'garden-7b', tuning: { context_size: null, max_tokens: 2000, temperature: 0.3, top_p: 0.9 } });
  await settings(page).getByRole('button', { name: 'Test connection' }).scrollIntoViewIfNeeded();
  await shoot(page, 'server');
});

test('a server that does not answer says why', async ({ page }) => {
  await open(page, '/settings/?section=summaries', { testProblem: 'LM Studio or another server could not be reached.' });
  await settings(page).getByRole('radio', { name: /LM Studio or another server/ }).check();
  await settings(page).getByRole('button', { name: 'Test connection' }).click();
  await expect(settings(page).getByRole('alert')).toHaveText('LM Studio or another server could not be reached.');
});

test('a cloud model says about what it costs, and offers the cheap one', async ({ page }) => {
  await open(page, '/settings/?section=privacy');
  await page.getByRole('switch', { name: 'Send to cloud services' }).click();
  await page.getByRole('button', { name: 'Allow', exact: true }).click();
  await page.getByRole('navigation', { name: 'Settings sections' }).getByRole('button', { name: 'Summaries' }).click();
  await settings(page).getByRole('radio', { name: /Claude/ }).check();
  const cost = settings(page).getByRole('note', { name: 'Cost' });
  await expect(cost).toContainText('A summary of a one-hour meeting costs about $0.04 with this model.');
  await expect(cost).toContainText('Prices checked 22 December 2026');
  await cost.scrollIntoViewIfNeeded();
  await shoot(page, 'cost');
  await cost.getByRole('button', { name: 'price page' }).click();
  expect(await calls(page, 'price_page_open')).toEqual([{ provider: 'claude' }]);
  await cost.getByRole('button', { name: 'Use claude-haiku-5-5' }).click();
  await expect(cost).toContainText('about $0.002 with this model. It is the one suggested for a low cost.');
});

test('the guide says what suits this computer and times the chosen model', async ({ page }) => {
  await open(page, '/settings/?section=summaries');
  const guide = settings(page).getByRole('group', { name: 'What suits this computer' });
  await expect(guide).toContainText('This computer: Apple silicon, 16 GB of memory.');
  await expect(guide.getByRole('button', { name: 'Test speed' })).toHaveCount(0);
  await settings(page).getByRole('radio', { name: /Built-in model/ }).check();
  await guide.getByRole('button', { name: 'Test speed' }).click();
  await expect(guide.getByRole('status')).toHaveText('Summarising a made-up three-minute meeting');
  await guide.getByRole('button', { name: 'Stop' }).click();
  await expect(guide.getByRole('alert')).toHaveCount(0);
  await guide.getByRole('button', { name: 'Test speed' }).click();
  await page.evaluate(() => (window as unknown as { __sum: { endTest: () => void } }).__sum.endTest());
  await expect(guide.getByRole('status')).toHaveText('Qwen 3.5 4B summarised a made-up three-minute meeting in 12 seconds.');
  await guide.scrollIntoViewIfNeeded();
  await shoot(page, 'guide');
});

test('a name is suggested while renaming, and kept only when saved', async ({ page }) => {
  await open(page, '/');
  const side = page.getByRole('navigation', { name: 'Library' });
  await side.getByRole('link', { name: /^Pond committee/ }).click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Rename' }).click();
  const field = side.getByRole('textbox', { name: 'New name for Pond committee' });
  await side.getByRole('button', { name: 'Suggest a name' }).click();
  await expect(field).toHaveValue('Two benches and a seed swap');
  await shoot(page, 'suggest');
  await field.press('Enter');
  await expect(side.getByRole('link', { name: /Two benches and a seed swap/ })).toBeVisible();
});

test('why no name could be suggested is said beside the field', async ({ page }) => {
  await open(page, '/', { suggestProblem: 'Choose a model for Ollama in Settings, Summaries.' });
  const side = page.getByRole('navigation', { name: 'Library' });
  await side.getByRole('link', { name: /^Pond committee/ }).click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Rename' }).click();
  await side.getByRole('button', { name: 'Suggest a name' }).click();
  await expect(side.getByRole('alert')).toHaveText('Choose a model for Ollama in Settings, Summaries.');
  await expect(side.getByRole('textbox', { name: 'New name for Pond committee' })).toHaveValue('Pond committee');
});

test('the name format shows an example as it is typed', async ({ page }) => {
  await open(page, '/settings/?section=summaries');
  const group = settings(page).getByRole('group', { name: 'Name format' });
  const field = group.getByRole('textbox', { name: 'Name format' });
  await expect(field).toHaveValue('{topic}');
  await expect(group.getByRole('status')).toHaveText('Benches by the pond');
  await field.fill('{date}');
  await expect(group.getByRole('status')).toHaveText('2026-11-12');
  await group.getByRole('button', { name: 'Add topic' }).click();
  await expect(field).toHaveValue('{date} {topic}');
  await expect(field).toBeFocused();
  await expect(group.getByRole('status')).toHaveText('2026-11-12 Benches by the pond');
  await group.scrollIntoViewIfNeeded();
  await shoot(page, 'format');
  expect(await calls(page, 'name_format_set')).toEqual([]);
  await field.press('Enter');
  expect(await calls(page, 'name_format_set')).toEqual([{ format: '{date} {topic}' }]);
});

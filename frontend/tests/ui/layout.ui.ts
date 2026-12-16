import { expect, test, type Page } from '@playwright/test';
import path from 'node:path';

// Phase P: one resizable layout for the live and saved meeting, Hide transcript, and notes that
// read as a page (PP1, PP2). Made-up data from mock-tauri.js.
const OUT = path.join(__dirname, 'screenshots');
const MOCK = path.join(__dirname, 'mock-tauri.js');

async function open(page: Page, url: string) {
  await page.addInitScript({ path: MOCK });
  await page.addInitScript(() => {
    const internals = (window as unknown as { __TAURI_INTERNALS__: { invoke: (c: string, a?: Record<string, unknown>) => Promise<unknown> } }).__TAURI_INTERNALS__;
    const base = internals.invoke.bind(internals);
    let recording = false;
    const state = () => ({ is_recording: recording, is_paused: false, is_active: recording, recording_duration: recording ? 61 : null, active_duration: recording ? 61 : null });
    const extra: Record<string, () => unknown> = {
      get_recording_state: state,
      is_recording: () => recording,
      api_recording_level: () => 0.3,
    };
    internals.invoke = (command, args) => {
      if (command === 'start_recording_with_devices_and_meeting') recording = true;
      return command in extra ? Promise.resolve(extra[command]()) : base(command, args);
    };
  });
  await page.goto(url);
  await page.waitForLoadState('networkidle');
  await page.waitForTimeout(800);
}

async function shot(page: Page, name: string) {
  await page.screenshot({ path: path.join(OUT, `${name}-${test.info().project.name}.png`) });
}

async function dragSeparatorTo(page: Page, fraction: number) {
  const separator = page.getByRole('separator', { name: /Resize transcript/ });
  const box = (await separator.boundingBox())!;
  const area = (await page.getByTestId('meeting-split').boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(area.x + area.width * fraction, box.y + box.height / 2, { steps: 8 });
  await page.mouse.up();
  return separator;
}

test('saved meeting: the divider moves well past half and is remembered', async ({ page }) => {
  await open(page, '/meeting-details?id=meeting-1');
  const separator = await dragSeparatorTo(page, 0.75);
  await expect(separator).toHaveAttribute('aria-valuenow', /^(7[0-9]|80)$/);
  await dragSeparatorTo(page, 0.22);
  await expect(separator).toHaveAttribute('aria-valuenow', /^(2[0-5])$/);
  await page.reload();
  await page.waitForLoadState('networkidle');
  await expect(page.getByRole('separator', { name: /Resize transcript/ })).toHaveAttribute('aria-valuenow', /^(2[0-5])$/);
});

test('saved meeting: Hide transcript gives the notes the whole window, and it comes back', async ({ page }) => {
  await open(page, '/meeting-details?id=meeting-1');
  await page.getByRole('button', { name: 'Hide transcript' }).click();
  await expect(page.getByRole('region', { name: 'Transcript' })).toBeHidden();
  await expect(page.getByRole('separator', { name: /Resize transcript/ })).toBeHidden();
  await page.getByRole('tab', { name: 'My notes' }).click();
  await expect(page.locator('[contenteditable="true"]').first()).toBeVisible();
  await shot(page, '30-meeting-transcript-hidden');
  await page.reload();
  await page.waitForLoadState('networkidle');
  await expect(page.getByRole('region', { name: 'Transcript' })).toBeHidden();
  await page.getByRole('button', { name: 'Show transcript' }).click();
  await expect(page.getByRole('region', { name: 'Transcript' })).toBeVisible();
});

test('recording: transcript and notes share a divider, and the transcript can be hidden', async ({ page }) => {
  await open(page, '/');
  await page.getByRole('main').getByRole('button', { name: 'Start recording' }).click();
  const gotIt = page.getByRole('button', { name: 'Got it' });
  if (await gotIt.isVisible().catch(() => false)) await gotIt.click();
  const separator = await dragSeparatorTo(page, 0.35);
  await expect(separator).toHaveAttribute('aria-valuenow', /^(3[0-9])$/);
  await shot(page, '31-recording-split');
  await page.getByRole('button', { name: 'Hide transcript' }).click();
  await expect(page.getByRole('region', { name: 'Live transcript' })).toBeHidden();
  await expect(page.getByRole('complementary', { name: 'My notes' })).toBeVisible();
  // Recording carries on: the stop control is still there
  await expect(page.getByRole('button', { name: /Stop recording/ })).toBeVisible();
  await shot(page, '32-recording-transcript-hidden');
  await page.getByRole('button', { name: 'Show transcript' }).click();
  await expect(page.getByRole('region', { name: 'Live transcript' })).toBeVisible();
});

test('notes read as a page: no block handles or slash hint', async ({ page }) => {
  await open(page, '/meeting-details?id=meeting-1');
  await page.getByRole('tab', { name: 'My notes' }).click();
  const editor = page.locator('[contenteditable="true"]').first();
  await editor.click();
  await expect(page.getByText(/type .\/. for commands/i)).toHaveCount(0);
  await page.keyboard.type('- Venue booked');
  await page.keyboard.press('Enter');
  await page.keyboard.type('Budget check');
  await editor.hover();
  await expect(page.locator('.bn-side-menu')).toHaveCount(0);
  await expect(editor.locator('[data-content-type="bulletListItem"]', { hasText: 'Venue booked' })).toHaveCount(1);
  await shot(page, '33-notes-page');
});

test('Generate says it uses your notes when there are notes (PP3)', async ({ page }) => {
  await open(page, '/meeting-details?id=meeting-1');
  await page.getByRole('tab', { name: 'Summary' }).click();
  await expect(page.getByRole('button', { name: /Summary \(uses your notes\)/ })).toBeVisible();
});

async function catchClipboard(page: Page) {
  await page.addInitScript(() => {
    const w = window as unknown as { __copied: string[] };
    w.__copied = [];
    Object.defineProperty(navigator, 'clipboard', { value: { writeText: async (t: string) => { w.__copied.push(t); } }, configurable: true });
  });
}
const copied = (page: Page) => page.evaluate(() => (window as unknown as { __copied: string[] }).__copied);

test('saved meeting: Copy notes + transcript copies a prompt, the notes and the transcript (PP4)', async ({ page }) => {
  await catchClipboard(page);
  await open(page, '/meeting-details?id=meeting-1');
  await page.getByRole('button', { name: 'Copy notes and transcript for another AI' }).click();
  await expect(page.getByRole('button', { name: 'Notes and transcript copied' })).toBeVisible();
  const [text] = await copied(page);
  expect(text).toMatch(/^Please write a clear summary/);
  expect(text).toContain('# Weekly planning');
  expect(text).toContain('First two items are funded from the current budget');
  expect(text).toMatch(/<transcript>\n\[\d{2}:\d{2}\] /);
});

test('recording: Copy notes + transcript is beside the live notes (PP4)', async ({ page }) => {
  await catchClipboard(page);
  await open(page, '/');
  await page.getByRole('main').getByRole('button', { name: 'Start recording' }).click();
  const gotIt = page.getByRole('button', { name: 'Got it' });
  if (await gotIt.isVisible().catch(() => false)) await gotIt.click();
  await page.locator('[contenteditable="true"]').first().click();
  await page.keyboard.type('Ask about the deadline');
  await page.waitForTimeout(800);
  await page.getByRole('button', { name: 'Copy notes and transcript for another AI' }).click();
  await expect.poll(async () => (await copied(page))[0] ?? '').toContain('Ask about the deadline');
});

/** The page subscribes to events asynchronously; firing before it has would be lost. */
async function waitForListener(page: Page, event: string) {
  await expect.poll(() => page.evaluate((e) => ((window as unknown as { __mockArgs: [string, { event?: string }][] }).__mockArgs)
    .some(([c, a]) => c === 'plugin:event|listen' && a?.event === e), event)).toBe(true);
}

test('recording: words show as they are spoken, then the final line replaces them (PP6)', async ({ page }) => {
  await open(page, '/');
  // The mark in the sidebar is still until a recording runs
  const mark = page.getByTestId('mark').first();
  await expect(mark).toHaveAttribute('data-moving', 'false');
  await page.getByRole('main').getByRole('button', { name: 'Start recording' }).click();
  const gotIt = page.getByRole('button', { name: 'Got it' });
  if (await gotIt.isVisible().catch(() => false)) await gotIt.click();
  const emit = (event: string, payload: unknown) => page.evaluate(([e, p]) => (window as unknown as { __emit: (e: string, p: unknown) => void }).__emit(e as string, p), [event, payload] as const);
  const live = page.getByRole('region', { name: 'Live transcript' });
  await expect(mark).toHaveAttribute('data-moving', 'true');
  await waitForListener(page, 'transcript-preview');
  await emit('transcript-preview', { text: 'The benches by the', audio_start_time: 2, generation: 7 });
  await expect(live.getByTestId('live-preview')).toHaveText(/The benches by the/);
  await emit('transcript-preview', { text: 'The benches by the pond need paint', audio_start_time: 2, generation: 7 });
  await expect(live.getByTestId('live-preview')).toHaveText(/The benches by the pond need paint/);
  await shot(page, '34-recording-live-preview');
  await emit('transcript-update', { text: 'The benches by the pond need paint.', timestamp: '10:00:02', source: 'Audio', sequence_id: 1, chunk_start_time: 2, is_partial: false, confidence: 0.9, audio_start_time: 2, audio_end_time: 5, duration: 3 });
  await expect(live.getByTestId('live-preview')).toHaveCount(0);
  await expect(live.getByText('The benches by the pond need paint.')).toBeVisible();
});

test('recording: a preview goes when its line ends with no text (PP6)', async ({ page }) => {
  await open(page, '/');
  await page.getByRole('main').getByRole('button', { name: 'Start recording' }).click();
  const gotIt = page.getByRole('button', { name: 'Got it' });
  if (await gotIt.isVisible().catch(() => false)) await gotIt.click();
  const emit = (event: string, payload: unknown) => page.evaluate(([e, p]) => (window as unknown as { __emit: (e: string, p: unknown) => void }).__emit(e as string, p), [event, payload] as const);
  const live = page.getByRole('region', { name: 'Live transcript' });
  await waitForListener(page, 'transcript-preview-clear');
  await emit('transcript-preview', { text: 'Thank you', audio_start_time: 9, generation: 3 });
  await expect(live.getByTestId('live-preview')).toBeVisible();
  await emit('transcript-preview-clear', null);
  await expect(live.getByTestId('live-preview')).toHaveCount(0);
});

test('recording: a growing transcript never overlaps itself and rests above the controls (2026-12-02)', async ({ page }) => {
  await open(page, '/');
  await page.getByRole('main').getByRole('button', { name: 'Start recording' }).click();
  const gotIt = page.getByRole('button', { name: 'Got it' });
  if (await gotIt.isVisible().catch(() => false)) await gotIt.click();
  const emit = (event: string, payload: unknown) => page.evaluate(([e, p]) => (window as unknown as { __emit: (e: string, p: unknown) => void }).__emit(e as string, p), [event, payload] as const);
  const live = page.getByRole('region', { name: 'Live transcript' });
  await waitForListener(page, 'transcript-update');
  const expectNoOverlap = async () => {
    // A line is measured just after it is drawn; an overlap that stays for a second fails
    await expect(async () => {
      const boxes = await live.locator('[id^="segment-"]').evaluateAll((els) => els.map((e) => { const r = e.getBoundingClientRect(); return { top: r.top, bottom: r.bottom }; }));
      const ordered = [...boxes].sort((a, b) => a.top - b.top);
      for (let i = 1; i < ordered.length; i++) expect(ordered[i].top).toBeGreaterThanOrEqual(ordered[i - 1].bottom - 1);
    }).toPass({ timeout: 1000, intervals: [50, 100] });
  };
  // Lines come in a few seconds apart (some close enough to join a paragraph), enough to scroll
  for (let i = 0; i < 60; i++) {
    const start = i * (i % 3 === 0 ? 6 : 2);
    await emit('transcript-update', { text: `Line number ${i} is said here and it carries on for a little while longer so it wraps.`, timestamp: '10:00:00', source: 'Audio', sequence_id: i + 1, chunk_start_time: start, is_partial: false, confidence: 0.9, audio_start_time: start, audio_end_time: start + 1.5, duration: 1.5 });
    await page.waitForTimeout(60);
    await expectNoOverlap();
  }
  await page.waitForTimeout(2500); // the typewriter finishes the last line
  // The transcript follows the newest words without anyone scrolling (2026-12-03)
  const newest = await live.locator('[id^="segment-"]').last().boundingBox();
  const newestMid = newest ? newest.y + newest.height / 2 : 0;
  const controlsAt = (await page.getByRole('button', { name: /Stop recording/ }).boundingBox())!.y;
  expect(newestMid).toBeLessThan(controlsAt);
  await expectNoOverlap();
  const lastBottom = Math.max(...(await live.locator('[id^="segment-"]').evaluateAll((els) => els.map((e) => e.getBoundingClientRect().bottom))));
  const controls = (await page.getByRole('button', { name: /Stop recording/ }).boundingBox())!;
  expect(lastBottom).toBeLessThanOrEqual(controls.y - 60);
});

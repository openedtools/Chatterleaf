import { expect, test, type Page } from '@playwright/test';
import path from 'node:path';

// The recording view in cut paper (plan PAD11), against mock-tauri.js with a recording that runs
// 12 minutes 34 seconds and can be paused. Made-up lines only.
const OUT = path.join(__dirname, 'screenshots');

async function open(page: Page) {
  await page.addInitScript({ path: path.join(__dirname, 'mock-tauri.js') });
  await page.addInitScript(() => {
    const w = window as unknown as {
      __TAURI_INTERNALS__: { invoke: (c: string, a?: Record<string, unknown>) => Promise<unknown> };
      __emit: (e: string, p: unknown) => void;
    };
    const internals = w.__TAURI_INTERNALS__;
    const base = internals.invoke.bind(internals);
    let t = 0;
    let recording = false;
    // Speaking by default; the test switches to a steady room hum with window.__speaking = false
    (window as unknown as { __speaking: boolean }).__speaking = true;
    let paused = false;
    const extra: Record<string, () => unknown> = {
      get_recording_state: () => ({ is_recording: recording, is_paused: paused, is_active: recording && !paused, recording_duration: recording ? 754 : null, active_duration: recording ? 754 : null }),
      is_recording: () => recording,
      api_recording_level: () => {
        t += 0.45;
        // A room hum (made up) a little uneven; speech is words well above it with short gaps
        const hum = 0.12 + 0.01 * Math.sin(t * 3.1);
        if (!(window as unknown as { __speaking: boolean }).__speaking) return hum;
        return Math.round(t / 0.45) % 7 < 5 ? 0.5 + 0.15 * Math.abs(Math.sin(t)) : hum;
      },
      pause_recording: () => { paused = true; setTimeout(() => w.__emit('recording-paused', {}), 20); return null; },
      resume_recording: () => { paused = false; setTimeout(() => w.__emit('recording-resumed', {}), 20); return null; },
    };
    internals.invoke = (command, args) => {
      if (command === 'start_recording_with_devices_and_meeting') recording = true;
      return command in extra ? Promise.resolve(extra[command]()) : base(command, args);
    };
  });
  await page.goto('/');
  await page.waitForLoadState('networkidle');
  await page.waitForTimeout(600);
}

const LINES = [
  'Welcome back, everyone. Let us start with the garden plan for spring.',
  'The new benches by the pond arrive next week, two of them.',
  'Sam will paint the shed doors once the weather turns warm.',
  'We still need a date for the seed swap in the village hall.',
  'Let us pick the second Saturday of March and tell the neighbours.',
];

test('recording: the line into the leaf, "Recording" then "Paused", paper buttons, notes and a vine (PAD11)', async ({ page }) => {
  await open(page);
  await page.getByRole('main').getByRole('button', { name: 'Start recording' }).click();
  // The reminder to tell people may come up a moment after the start
  const gotIt = page.getByRole('button', { name: 'Got it' });
  if (await gotIt.waitFor({ timeout: 3000 }).then(() => true, () => false)) await gotIt.click();

  const live = page.getByRole('region', { name: 'Live transcript' });
  await expect(live.getByRole('heading', { name: 'Recording' })).toBeVisible();
  const line = live.locator('[data-leaf-line]');
  await expect(line).toBeVisible();
  await expect(line).toHaveAttribute('data-paused', 'false');
  // Speech lifts the line near the leaf
  await expect.poll(async () => Number(await line.getAttribute('data-voice'))).toBeGreaterThan(0.3);
  await expect(live.getByText('12:34', { exact: true })).toBeVisible();
  // The old hills and the capsule around the buttons are gone; the buttons are paper slips
  const stop = page.getByRole('button', { name: 'Stop recording' });
  await expect(stop.locator('[data-paper-slip]')).toHaveCount(1);
  // 12 minutes recorded: the width holds 15 minutes, and 15 leaves would be more than 14 across,
  // so a leaf every second minute (as on the iPhone)
  await expect(page.locator('[data-vine]')).toHaveAttribute('data-leaves', '6');

  // The newest three lines sit on paper notes; older ones are plain
  const emit = (event: string, payload: unknown) => page.evaluate(([e, p]) => (window as unknown as { __emit: (e: string, p: unknown) => void }).__emit(e as string, p), [event, payload] as const);
  await expect.poll(() => page.evaluate(() => ((window as unknown as { __mockArgs: [string, { event?: string }][] }).__mockArgs)
    .some(([c, a]) => c === 'plugin:event|listen' && a?.event === 'transcript-update'))).toBe(true);
  for (const [i, text] of LINES.entries()) {
    const start = 600 + i * 30;
    await emit('transcript-update', { text, timestamp: '10:00:00', source: 'Audio', sequence_id: i + 1, chunk_start_time: start, is_partial: false, confidence: 0.9, audio_start_time: start, audio_end_time: start + 4, duration: 4 });
    await page.waitForTimeout(80);
  }
  await page.waitForTimeout(2500); // the typewriter finishes the last line
  await expect(live.locator('[data-paper-note]')).toHaveCount(3);
  await expect(live.locator('[data-paper-note]').first()).toContainText(LINES[2]);
  await page.mouse.move(1200, 20);
  await page.waitForTimeout(300);
  // Catch a frame mid-word for the picture
  await expect.poll(async () => Number(await line.getAttribute('data-voice')), { intervals: [20] }).toBeGreaterThan(0.7);
  await page.screenshot({ path: path.join(OUT, `70-recording-paper-${test.info().project.name}.png`) });
  await line.screenshot({ path: path.join(OUT, `72-leaf-line-speaking-${test.info().project.name}.png`) });

  // A steady room hum leaves the line flat and still
  await page.evaluate(() => { (window as unknown as { __speaking: boolean }).__speaking = false; });
  await expect.poll(async () => line.getAttribute('data-voice'), { timeout: 5000 }).toBe('0.00');
  await page.waitForTimeout(300);
  await page.screenshot({ path: path.join(OUT, `73-recording-paper-silent-${test.info().project.name}.png`) });
  await line.screenshot({ path: path.join(OUT, `74-leaf-line-silent-${test.info().project.name}.png`) });
  await page.evaluate(() => { (window as unknown as { __speaking: boolean }).__speaking = true; });

  await page.getByRole('button', { name: 'Pause recording' }).click();
  await expect(live.getByRole('heading', { name: 'Paused' })).toBeVisible();
  await expect(line).toHaveAttribute('data-paused', 'true');
  await expect(line).toHaveAttribute('data-voice', '0.00');
  await expect(page.getByRole('button', { name: 'Resume recording' })).toBeVisible();
  await page.mouse.move(1200, 20);
  await page.waitForTimeout(300);
  await page.screenshot({ path: path.join(OUT, `71-recording-paper-paused-${test.info().project.name}.png`) });
  await page.getByRole('button', { name: 'Resume recording' }).click();
  await expect(live.getByRole('heading', { name: 'Recording' })).toBeVisible();
});

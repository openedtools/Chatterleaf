import { expect, test } from '@playwright/test';
import path from 'node:path';

// The first recording after an update starts at once while the speech model loads alongside it
// (owner report 2026-12-19). Against mock-tauri.js; the model is "loading" until the test says.

test('recording: a calm note while the speech model gets ready, gone once it is ready', async ({ page }) => {
  await page.addInitScript({ path: path.join(__dirname, 'mock-tauri.js') });
  await page.addInitScript(() => {
    const w = window as unknown as {
      __TAURI_INTERNALS__: { invoke: (c: string, a?: Record<string, unknown>) => Promise<unknown> };
    };
    const internals = w.__TAURI_INTERNALS__;
    const base = internals.invoke.bind(internals);
    let recording = false;
    const extra: Record<string, () => unknown> = {
      get_recording_state: () => ({ is_recording: recording, is_paused: false, is_active: recording, recording_duration: recording ? 5 : null, active_duration: recording ? 5 : null }),
      is_recording: () => recording,
      // Loading began before the screen listened: it asks once
      api_speech_model_loading: () => recording,
    };
    internals.invoke = (command, args) => {
      if (command === 'start_recording_with_devices_and_meeting') recording = true;
      return command in extra ? Promise.resolve(extra[command]()) : base(command, args);
    };
  });
  await page.goto('/');
  await page.waitForLoadState('networkidle');
  await page.waitForTimeout(600);

  await page.getByRole('main').getByRole('button', { name: 'Start recording' }).click();
  const gotIt = page.getByRole('button', { name: 'Got it' });
  if (await gotIt.waitFor({ timeout: 3000 }).then(() => true, () => false)) await gotIt.click();

  const live = page.getByRole('region', { name: 'Live transcript' });
  await expect(live.getByRole('heading', { name: 'Recording' })).toBeVisible();
  const note = live.locator('[data-speech-model-loading]');
  await expect(note).toHaveText(/Getting ready to transcribe\. The first time after an update this can take a minute\./);
  await expect(note).toHaveText(/Recording goes on meanwhile, and your words appear once it is ready\./);
  await page.screenshot({ path: path.join(__dirname, 'screenshots', `model-loading-${test.info().project.name}.png`) });

  await expect.poll(() => page.evaluate(() => ((window as unknown as { __mockArgs: [string, { event?: string }][] }).__mockArgs)
    .some(([c, a]) => c === 'plugin:event|listen' && a?.event === 'speech-model-ready'))).toBe(true);
  await page.evaluate(() => (window as unknown as { __emit: (e: string, p: unknown) => void }).__emit('speech-model-ready', null));
  await expect(note).toHaveCount(0);
  await expect(live.getByRole('heading', { name: 'Recording' })).toBeVisible();
});

test('recording: a late "still loading" answer never brings the note back after "ready"', async ({ page }) => {
  await page.addInitScript({ path: path.join(__dirname, 'mock-tauri.js') });
  await page.addInitScript(() => {
    const w = window as unknown as {
      __TAURI_INTERNALS__: { invoke: (c: string, a?: Record<string, unknown>) => Promise<unknown> };
      __answerLoading: (on: boolean) => void;
    };
    const internals = w.__TAURI_INTERNALS__;
    const base = internals.invoke.bind(internals);
    let recording = false;
    // The question about loading is answered only when the test says, after the events
    let answer: (on: boolean) => void = () => {};
    w.__answerLoading = (on) => answer(on);
    const extra: Record<string, () => unknown> = {
      get_recording_state: () => ({ is_recording: recording, is_paused: false, is_active: recording, recording_duration: recording ? 5 : null, active_duration: recording ? 5 : null }),
      is_recording: () => recording,
    };
    internals.invoke = (command, args) => {
      if (command === 'start_recording_with_devices_and_meeting') recording = true;
      if (command === 'api_speech_model_loading') {
        (window as unknown as { __mockCalls: string[] }).__mockCalls.push(command);
        return new Promise((resolve) => { answer = resolve; });
      }
      return command in extra ? Promise.resolve(extra[command]()) : base(command, args);
    };
  });
  await page.goto('/');
  await page.waitForLoadState('networkidle');
  await page.waitForTimeout(600);

  await page.getByRole('main').getByRole('button', { name: 'Start recording' }).click();
  const gotIt = page.getByRole('button', { name: 'Got it' });
  if (await gotIt.waitFor({ timeout: 3000 }).then(() => true, () => false)) await gotIt.click();

  const live = page.getByRole('region', { name: 'Live transcript' });
  await expect(live.getByRole('heading', { name: 'Recording' })).toBeVisible();
  await expect.poll(() => page.evaluate(() => (window as unknown as { __mockCalls: string[] }).__mockCalls.includes('api_speech_model_loading'))).toBe(true);
  const emit = (event: string) => page.evaluate((e) => (window as unknown as { __emit: (e: string, p: unknown) => void }).__emit(e, null), event);
  const note = live.locator('[data-speech-model-loading]');

  // While the note shows, "Listening for speech..." does not
  await emit('speech-model-loading');
  await expect(note).toBeVisible();
  await expect(live.getByText('Listening for speech...')).toHaveCount(0);

  await emit('speech-model-ready');
  await expect(note).toHaveCount(0);
  await expect(live.getByText('Listening for speech...')).toBeVisible();

  // The answer to the question asked at the start arrives last and is out of date
  await page.evaluate(() => (window as unknown as { __answerLoading: (on: boolean) => void }).__answerLoading(true));
  await page.waitForTimeout(500);
  await expect(note).toHaveCount(0);
});

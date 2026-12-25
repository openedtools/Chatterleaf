import { expect, test, type Page } from '@playwright/test';
import { mockCore } from './mock-core';

const SHOTS = process.env.SHOTS_DIR;

/** Sends what the core would send while recording */
async function rec(page: Page, events: unknown[]) {
  await page.evaluate((events) => {
    const r = (window as unknown as { __rec: { emit: (e: unknown) => void } }).__rec;
    for (const e of events) r.emit(e);
  }, events);
}

/** Level readings, twelve a second, starting at `from` seconds */
const levels = (peaks: number[], from: number) => peaks.map((peak, i) => ({ kind: 'level', peak, seconds: from + (i + 1) / 12 }));
const hum = (n: number) => Array.from({ length: n }, (_, i) => 0.02 + (i % 3) * 0.002);

const LINES = [
  'Welcome, everyone, to the garden club.',
  'First, the two new benches by the pond.',
  'Sam has a quote from the timber yard.',
  'And the water tap by the gate needs fixing.',
  'Kim offered to run a plant sale in the spring.',
];

async function calls(page: Page) {
  return page.evaluate(() => (window as unknown as { __rec: { calls: { cmd: string; args: Record<string, unknown> }[] } }).__rec.calls);
}

for (const scheme of ['light', 'dark'] as const) {
  test.describe(scheme, () => {
    test.use({ colorScheme: scheme });

    test('the leaf starts a recording; the screen shows the line, the time, notes and the vine', async ({ page }) => {
      await mockCore(page);
      await page.goto('/');
      await expect(page.getByText('Tap the leaf to record')).toBeVisible();
      await page.getByRole('button', { name: 'Recording choices' }).click();
      await expect(page.getByLabel('Microphone')).toHaveValue('Desk microphone');
      await expect(page.getByLabel(/Also record the computer's sound/)).toBeChecked();
      if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae4-home-${scheme}.png` });

      await page.getByRole('button', { name: 'Record', exact: true }).click();
      await expect(page).toHaveURL(/\/record\/$/);
      await expect(page.getByRole('heading', { name: 'Recording', exact: true })).toBeVisible();
      await expect(page.getByRole('timer')).toHaveText('00:00');
      // The model loads while the microphone already records
      await expect(page.locator('[data-ready-note]')).toContainText('Getting the speech model ready');
      // The sidebar says a recording is going
      await expect(page.getByRole('navigation', { name: 'Library' }).getByRole('link', { name: /Recording/ })).toBeVisible();

      // A room hum keeps the line flat; a voice over it makes it wave
      await rec(page, levels(hum(36), 0));
      await expect(page.locator('[data-leaf-line]')).toHaveAttribute('data-voice', '0.00');
      await rec(page, levels([0.3, 0.32, 0.28, 0.3], 3));
      await expect(page.locator('[data-leaf-line]')).not.toHaveAttribute('data-voice', '0.00');

      await rec(page, [{ kind: 'model', state: 'ready', message: null }]);
      await expect(page.locator('[data-ready-note]')).toHaveCount(0);
      await rec(
        page,
        LINES.map((text, i) => ({ kind: 'line', line: { id: `t${i}`, text, start: i * 24, end: i * 24 + 3, side: null } })),
      );
      // The newest three on paper notes, older ones plain
      await expect(page.locator('[data-paper-note]')).toHaveCount(3);
      await expect(page.locator('.older-line')).toHaveCount(2);
      await expect(page.locator('[data-paper-note]').last()).toContainText('Kim offered');
      await rec(page, levels([0.3, 0.25, 0.31], 125));
      await expect(page.getByRole('timer')).toHaveText('02:05');
      await expect(page.locator('[data-vine]')).toHaveAttribute('data-leaves', '1');
      if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae4-recording-${scheme}.png` });

      await page.getByRole('button', { name: 'Bookmark' }).click();
      // The time the core wrote down, not the page's own clock
      await expect(page.getByRole('status').filter({ hasText: 'Bookmark at 01:05' })).toBeVisible();
      // And beside the words being said then
      await expect(page.locator('.bookmark-mark')).toHaveText('Bookmark 1:05');
      if (SHOTS) await page.screenshot({ path: `${SHOTS}/bookmark-live-${scheme}.png` });

      await page.getByRole('button', { name: 'Pause' }).click();
      await expect(page.getByRole('heading', { name: 'Paused' })).toBeVisible();
      await expect(page.locator('[data-leaf-line]')).toHaveAttribute('data-voice', '0.00');
      await rec(page, levels([0.3, 0.3], 126));
      await expect(page.getByRole('timer')).toHaveText('02:05');
      if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae4-paused-${scheme}.png` });
      await page.getByRole('button', { name: 'Resume' }).click();
      await expect(page.getByRole('heading', { name: 'Recording', exact: true })).toBeVisible();

      // Choosing another microphone switches it at once
      await page.getByLabel('Microphone').selectOption('Built-in microphone');
      await expect.poll(async () => (await calls(page)).some((c) => c.cmd === 'recording_set_microphone' && c.args.name === 'Built-in microphone')).toBe(true);

      await page.getByRole('button', { name: 'Stop' }).click();
      await expect(page).toHaveURL(/\/meeting\/\?id=meeting-recording-test/);
    });
  });
}

test('without a speech model the leaf says why and nothing starts', async ({ page }) => {
  await mockCore(page, { recorder: { modelProblem: 'Parakeet v3 is not downloaded yet. Download it in Settings, Transcription.' } });
  await page.goto('/');
  await expect(page.getByText('Parakeet v3 is not downloaded yet.').first()).toBeVisible();
  await page.getByRole('button', { name: 'Record', exact: true }).click();
  await expect(page.locator('.rec-problem')).toContainText('not downloaded yet');
  await expect(page).toHaveURL(/localhost:\d+\/$/);
});

test('a problem about the microphone permission offers the way to fix it', async ({ page }) => {
  await mockCore(page, { recorder: { live: true } });
  await page.goto('/record/');
  await expect(page.getByRole('heading', { name: 'Recording', exact: true })).toBeVisible();
  await rec(page, [
    {
      kind: 'problem',
      message: 'No sound is reaching Chatterleaf from the microphone. If you said no when the Mac asked, allow Chatterleaf in System Settings, Privacy & Security, Microphone.',
    },
  ]);
  await page.getByRole('button', { name: 'Open Privacy & Security' }).click();
  await expect.poll(async () => (await calls(page)).some((c) => c.cmd === 'open_privacy_settings' && c.args.which === 'microphone')).toBe(true);
});

for (const scheme of ['light', 'dark'] as const) {
  test(`the floating recorder rests as the leaf and the time, and opens into a strip (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await page.setViewportSize({ width: 176, height: 72 });
    await mockCore(page, { recorder: { label: 'recorder', live: true } });
    await page.goto('/float/');
    await expect(page.getByTestId('float')).toBeVisible();
    // Sent again until the window is listening (it may still be subscribing when it first shows)
    await expect(async () => {
      await rec(page, [...levels(hum(24), 0), ...levels([0.3, 0.3, 0.32], 252)]);
      await expect(page.getByRole('timer')).toHaveText('04:12', { timeout: 1000 });
    }).toPass();
    await expect(page.getByRole('button', { name: 'Pause' })).toHaveCount(0);
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae4-float-rest-${scheme}.png` });

    await rec(page, [{ kind: 'line', line: { id: 't1', text: 'Kim offered to run a plant sale in the spring.', start: 240, end: 243, side: 'mic' } }]);
    await page.setViewportSize({ width: 560, height: 72 });
    await page.getByTestId('float').hover();
    await expect(page.getByRole('button', { name: 'Pause' })).toBeVisible();
    await expect(page.getByRole('button', { name: 'Stop' })).toBeVisible();
    await expect(page.getByRole('button', { name: 'Bookmark' })).toBeVisible();
    await expect(page.getByText('Kim offered to run a plant sale')).toBeVisible();
    await expect.poll(async () => (await calls(page)).some((c) => c.cmd === 'plugin:window|set_size')).toBe(true);
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae4-float-open-${scheme}.png` });

    // It says it worked, then the last line is back
    await page.getByRole('button', { name: 'Bookmark' }).click();
    await expect(page.getByText('Bookmark at 01:05')).toBeVisible();
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/bookmark-float-${scheme}.png` });
    await expect(page.getByText('Kim offered to run a plant sale')).toBeVisible();

    await page.getByRole('button', { name: 'Pause' }).click();
    await expect(page.getByRole('button', { name: 'Resume' })).toBeVisible();
    await page.getByRole('button', { name: 'Hide the floating recorder' }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.cmd === 'recorder_float' && c.args.show === false)).toBe(true);
    await page.getByRole('button', { name: 'Open Chatterleaf' }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.cmd === 'show_main_window')).toBe(true);
  });
}

test('quitting while recording asks first: keep recording, or stop, save and quit', async ({ page }) => {
  await mockCore(page, { recorder: { live: true } });
  await page.goto('/record/');
  await expect(page.getByRole('heading', { name: 'Recording', exact: true })).toBeVisible();
  await rec(page, [{ kind: 'quit_asked' }]);
  const ask = page.getByRole('alertdialog', { name: 'A recording is going' });
  await expect(ask).toBeVisible();
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae4-quit-light.png` });
  await ask.getByRole('button', { name: 'Keep recording' }).click();
  await expect(ask).toHaveCount(0);
  expect((await calls(page)).some((c) => c.cmd === 'recording_stop_and_quit')).toBe(false);
  await rec(page, [{ kind: 'quit_asked' }]);
  await expect(ask).toBeVisible();
  // Tab stays in the question
  for (const name of ['Stop, save and quit', 'Keep recording', 'Stop, save and quit']) {
    await page.keyboard.press('Tab');
    await expect(page.getByRole('button', { name })).toBeFocused();
  }
  await page.getByRole('button', { name: 'Stop, save and quit' }).click();
  await expect.poll(async () => (await calls(page)).some((c) => c.cmd === 'recording_stop_and_quit')).toBe(true);
});

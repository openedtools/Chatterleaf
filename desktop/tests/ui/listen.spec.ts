import { expect, test, type Page } from '@playwright/test';
import { mockCore } from './mock-core';
import { mockMore } from './mock-ae5b';
import { mockAe6, type Ae6Options } from './mock-ae6';

// Listen (a prototype): the meeting's audio, from any line, and the short version. The audio is
// silence made here, as long as the made-up meeting, played by the browser itself.

const SHOTS = process.env.SHOTS_DIR;
const POND = 'meeting-pond-committee';
const WRITTEN = `Next steps for the pond.

## Decisions

- Buy two benches for the pond [7:10]
- Fix the water tap by the gate [15:03]

## Action items

- [ ] **Lou**: Organise the seed swap for 8 March [22:10]`;

async function open(page: Page, options: Ae6Options = {}, problem: string | null = null) {
  await mockCore(page);
  await mockMore(page);
  await mockAe6(page, options);
  await page.addInitScript((why) => {
    const w = window as unknown as { __TAURI_INTERNALS__: { invoke: (cmd: string, args: unknown) => Promise<unknown>; convertFileSrc?: (id: string, protocol: string) => string }; __asked: string[] };
    const inner = w.__TAURI_INTERNALS__.invoke;
    w.__asked = [];
    w.__TAURI_INTERNALS__.invoke = async (cmd, args) => (cmd === 'listen_problem' ? why : inner(cmd, args));
    let src: string | null = null;
    w.__TAURI_INTERNALS__.convertFileSrc = (id, protocol) => {
      w.__asked.push(`${protocol}:${id}`);
      if (why) return 'data:audio/wav;base64,AAAA';
      if (src) return src;
      const rate = 3000;
      const seconds = 1920;
      const head = new DataView(new ArrayBuffer(44));
      const put = (at: number, s: string) => [...s].forEach((c, i) => head.setUint8(at + i, c.charCodeAt(0)));
      put(0, 'RIFF');
      head.setUint32(4, 36 + rate * seconds, true);
      put(8, 'WAVEfmt ');
      head.setUint32(16, 16, true);
      head.setUint16(20, 1, true);
      head.setUint16(22, 1, true);
      head.setUint32(24, rate, true);
      head.setUint32(28, rate, true);
      head.setUint16(32, 1, true);
      head.setUint16(34, 8, true);
      put(36, 'data');
      head.setUint32(40, rate * seconds, true);
      src = URL.createObjectURL(new Blob([head.buffer, new Uint8Array(rate * seconds).fill(128)], { type: 'audio/wav' }));
      return src;
    };
  }, problem);
  await page.goto(`/meeting/?id=${POND}`);
}
const player = (page: Page) => page.getByRole('region', { name: 'Listen' });
const at = (page: Page) => page.locator('.listen audio').evaluate((a: HTMLAudioElement) => a.currentTime);
const put = (page: Page, t: number) => page.locator('.listen audio').evaluate((a: HTMLAudioElement, t) => void (a.currentTime = t), t);
const write = (page: Page) =>
  page.evaluate(([id, text]) => (window as unknown as { __summary: { emit: (e: unknown) => void } }).__summary.emit({ meeting_id: id, state: 'done', text, decision_times: [{ text: 'Buy two benches for the pond', at: 430 }] }), [POND, WRITTEN]);

test('plays from the start and from a line, marking the line being said', async ({ page }) => {
  await open(page);
  await player(page).getByRole('button', { name: 'Play', exact: true }).click();
  await expect(player(page).getByRole('button', { name: 'Pause' })).toBeVisible();
  await expect(page.locator('#line-line-00')).toHaveAttribute('data-saying', 'true');
  expect(await page.evaluate(() => (window as unknown as { __asked: string[] }).__asked)).toEqual([`chatterleaf-audio:${POND}`]);

  await page.getByRole('button', { name: 'Play from 15:03' }).click();
  await expect(page.locator('#line-line-05')).toHaveAttribute('data-saying', 'true');
  await expect(page.locator('[data-saying]')).toHaveCount(1);
  expect(await at(page)).toBeGreaterThanOrEqual(903);
  await player(page).getByRole('button', { name: 'Forward 10 seconds' }).click();
  await expect.poll(() => at(page)).toBeGreaterThanOrEqual(912);
  await player(page).getByRole('button', { name: 'Pause' }).click();
  await expect(page.locator('[data-saying]')).toHaveCount(0);
});

test('the first press on a line begins there', async ({ page }) => {
  await open(page);
  await page.getByRole('button', { name: 'Play from 15:03' }).click();
  await expect(player(page).getByRole('button', { name: 'Pause' })).toBeVisible();
  await expect.poll(() => at(page)).toBeGreaterThanOrEqual(903);
  expect(await at(page)).toBeLessThan(920);
});

for (const scheme of ['light', 'dark'] as const) {
  test(`the short version plays only what the summary points to (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await open(page);
    const short = player(page).getByRole('button', { name: /^Short version/ });
    await expect(player(page)).toBeVisible();
    await expect(short, 'the sample summary cites no times').toHaveCount(0);
    await write(page);
    await expect(short).toHaveText(/Short version, \d+ min/);
    await short.click();
    await expect(player(page)).toContainText('Moment 1 of 3 Buy two benches for the pond');
    await expect.poll(() => at(page)).toBeGreaterThanOrEqual(429);
    // Its own line is marked, not the one before it
    await expect(page.locator('[data-saying]')).toHaveAttribute('id', 'line-line-04');
    await expect(page.locator('#line-line-04')).toHaveCSS('background-color', scheme === 'light' ? 'rgb(229, 232, 216)' : 'rgb(49, 53, 40)');
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/listen-${scheme}.png` });
    // The first moment ends and the next begins by itself
    await put(page, 468.8);
    await expect(player(page)).toContainText('Moment 2 of 3 Fix the water tap by the gate');
    await expect.poll(() => at(page)).toBeGreaterThanOrEqual(902);
    await player(page).getByRole('button', { name: 'Next' }).click();
    await expect(player(page)).toContainText('Moment 3 of 3');
    // After the last it stops, ready to begin again
    await put(page, 1500);
    await expect(player(page).getByRole('button', { name: 'Play', exact: true })).toBeVisible();
    await expect(player(page)).toContainText('Moment 1 of 3');
  });
}

test('a chosen speed is kept', async ({ page }) => {
  await open(page);
  await player(page).getByLabel('Speed').selectOption('1.5');
  await player(page).getByRole('button', { name: 'Play', exact: true }).click();
  await expect.poll(() => page.locator('.listen audio').evaluate((a: HTMLAudioElement) => a.playbackRate)).toBe(1.5);
  await page.reload();
  await expect(player(page).getByLabel('Speed')).toHaveValue('1.5');
});

test('with no audio here there is no player, and times are plain', async ({ page }) => {
  await open(page, { audio: { [POND]: { state: 'deleted', deleted_at: '2026-12-01T10:00:00Z' } } });
  await expect(page.getByRole('region', { name: 'Transcript' })).toBeVisible();
  await expect(player(page)).toHaveCount(0);
  await expect(page.getByRole('button', { name: /^Play from/ })).toHaveCount(0);
});

test('audio that does not play says why', async ({ page }) => {
  await open(page, {}, 'This meeting has no saved audio.');
  await player(page).getByRole('button', { name: 'Play', exact: true }).click();
  await expect(player(page).getByRole('alert')).toHaveText('This meeting has no saved audio.');
  await expect(player(page).getByRole('button', { name: 'Play', exact: true })).toBeVisible();
});

import { expect, test, type Page } from '@playwright/test';
import { mockCore } from './mock-core';
import { mockEngines } from './mock-engines';

// Parity, the recording screen: a dot beside lines the speech model was unsure of.

const SHOTS = process.env.SHOTS_DIR;
const rec = (page: Page, events: unknown[]) =>
  page.evaluate((events) => {
    const r = (window as unknown as { __rec: { emit: (e: unknown) => void } }).__rec;
    for (const e of events) r.emit(e);
  }, events);
const line = (id: number, text: string, confidence: number | null) => ({ kind: 'line', line: { id: `l${id}`, text, start: id * 4, end: id * 4 + 3, side: null, confidence } });

for (const scheme of ['light', 'dark'] as const) {
  test(`a dot marks lines the model was unsure of, in words too, and the switch hides them (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await mockCore(page);
    await mockEngines(page);
    await page.goto('/');
    await page.getByRole('button', { name: 'Record', exact: true }).click();
    await expect(page.getByRole('heading', { name: 'Recording', exact: true })).toBeVisible();
    await rec(page, [
      { kind: 'model', state: 'ready', message: null },
      line(1, 'Welcome, everyone, to the garden club.', 0.97),
      line(2, 'Sam has a quote from the timber yard.', 0.64),
      line(3, 'The heron nested by the sluice.', 0.31),
      line(4, 'A line from an engine that does not say.', null),
    ]);
    const live = page.getByRole('region', { name: 'Live transcript' });
    await expect(live.getByRole('img', { name: 'The model was a little unsure of this line' })).toHaveCount(1);
    await expect(live.getByRole('img', { name: 'The model was very unsure of this line' })).toHaveCount(1);
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/engines-dots-${scheme}.png` });
    await page.getByRole('navigation', { name: 'Library' }).getByRole('link', { name: 'Settings' }).click();
    await page.getByRole('navigation', { name: 'Settings sections' }).getByRole('button', { name: 'Transcription' }).click();
    await page.getByRole('switch', { name: 'Show unsure words' }).click();
    await page.getByRole('navigation', { name: 'Library' }).getByRole('link', { name: /Recording/ }).click();
    await expect(live).toContainText('The heron nested');
    await expect(live.locator('.unsure-dot')).toHaveCount(0);
  });
}

test('the screen says while the sound goes to Soniox, and stops saying it, with the reason, when it stays here', async ({ page }) => {
  await mockCore(page);
  await mockEngines(page);
  await page.goto('/');
  await page.getByRole('button', { name: 'Record', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Recording', exact: true })).toBeVisible();
  await rec(page, [{ kind: 'model', state: 'ready', message: null }, { kind: 'service', name: 'Soniox' }]);
  await expect(page.getByText('The sound goes to Soniox to be written down.')).toBeVisible();
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/engines-soniox-live.png` });
  const why = 'Soniox could not be reached or stopped answering, so from here this recording is transcribed on this computer. No words are lost.';
  await rec(page, [{ kind: 'service', name: null }, { kind: 'problem', message: why }]);
  await expect(page.getByText(why)).toHaveCount(1);
  await expect(page.getByText('The sound goes to Soniox')).toHaveCount(0);
});

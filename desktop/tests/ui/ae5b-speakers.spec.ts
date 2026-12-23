import { expect, test } from '@playwright/test';
import { mockCore } from './mock-core';
import { mockMore, moreCalls } from './mock-ae5b';

// Plan AE5b, speakers: Sounds like, Same person as (merge), Remove speaker, and a line's speaker
// split from there on.

const POND = 'meeting-pond-committee';
const SHOTS = process.env.SHOTS_DIR;

test('a speaker merged into another, then one taken away', async ({ page }) => {
  await mockCore(page);
  await mockMore(page);
  await page.goto(`/meeting/?id=${POND}`);
  const timeline = page.getByRole('region', { name: 'Who spoke when' });
  await timeline.getByRole('button', { name: 'Name Sam' }).click();
  const form = timeline.getByRole('form', { name: 'Name Sam' });
  const same = form.getByLabel('Same person as');
  const join = form.getByRole('group', { name: 'Join them' });
  await same.selectOption({ label: 'Priya' });
  await expect(join).toContainText('Everything of Sam becomes Priya. This cannot be undone.');
  await join.getByRole('button', { name: 'Keep apart' }).click();
  await expect(join).toHaveCount(0);
  expect((await moreCalls(page)).filter((c) => c.cmd === 'speaker_merge')).toEqual([]);
  await same.selectOption({ label: 'Priya' });
  await join.getByRole('button', { name: 'Join them' }).click();
  expect(await moreCalls(page)).toContainEqual({ cmd: 'speaker_merge', args: { meetingId: POND, from: 'S1', into: 'S2' } });
  await expect(timeline.getByRole('button', { name: 'Name Sam' })).toHaveCount(0);
  const transcript = page.getByRole('region', { name: 'Transcript' });
  await expect(transcript.locator('#line-line-00 .who')).toHaveText('Priya');

  await timeline.getByRole('button', { name: 'Name Lou' }).click();
  const lou = timeline.getByRole('form', { name: 'Name Lou' });
  await lou.getByRole('button', { name: 'Remove speaker' }).click();
  await expect(lou.getByText('Their lines keep their words, with no speaker.')).toBeVisible();
  await lou.getByRole('button', { name: 'Remove', exact: true }).click();
  expect(await moreCalls(page)).toContainEqual({ cmd: 'speaker_remove', args: { meetingId: POND, key: 'S3' } });
  await expect(timeline.getByRole('button', { name: 'Name Lou' })).toHaveCount(0);
});

for (const scheme of ['light', 'dark'] as const) {
  test(`an unnamed speaker shows who they sound like, and one click names them (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await mockCore(page);
    await mockMore(page, {
      soundsLike: {
        'meeting-heron': [
          { speaker_key: 'S1', person_id: 'person-lou', name: 'Lou', strength: 'likely', meetings: 2, best: true },
          { speaker_key: 'S1', person_id: 'person-sam', name: 'Sam', strength: 'possible', meetings: 1, best: false },
        ],
      },
    });
    await page.goto('/meeting/?id=meeting-heron');
    const timeline = page.getByRole('region', { name: 'Who spoke when' });
    await timeline.getByRole('button', { name: 'Name Speaker 1' }).click();
    const like = timeline.getByLabel('Sounds like');
    await expect(like).toContainText('Lou (likely), Sam (possible)');
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae5b-sounds-like-${scheme}.png` });
    await like.getByRole('button', { name: 'Lou' }).click();
    await expect(timeline.getByRole('button', { name: 'Name Lou' })).toBeVisible();
  });
}

test("a line's speaker is split from that line on", async ({ page }) => {
  await mockCore(page);
  await mockMore(page);
  await page.goto(`/meeting/?id=${POND}`);
  const transcript = page.getByRole('region', { name: 'Transcript' });
  // Sam's first line cannot start a split; a later one can
  await transcript.getByRole('button', { name: 'Change who said the line at 0:00' }).click();
  await expect(transcript.getByLabel('Speaker of the line at 0:00').locator('option', { hasText: 'From here on' })).toHaveCount(0);
  await transcript.getByLabel('Speaker of the line at 0:00').press('Escape');
  await transcript.getByRole('button', { name: 'Change who said the line at 15:03' }).click();
  await transcript.getByLabel('Speaker of the line at 15:03').selectOption({ label: 'From here on, a new speaker' });
  expect((await moreCalls(page)).find((c) => c.cmd === 'speaker_split')?.args).toMatchObject({ meetingId: POND });
  await expect(transcript.locator('#line-line-05 .who')).toHaveText('Speaker 4');
  await expect(transcript.locator('#line-line-00 .who')).toHaveText('Sam');
});

import { expect, test } from '@playwright/test';
import { mockCore } from './mock-core';
import { mockMore, moreCalls } from './mock-ae5b';

// Plan AE5b, People: grouped by folder, a person's panel with what they said, notes, This is me,
// Same person as (a merge) and forgetting a voice.

const SHOTS = process.env.SHOTS_DIR;

for (const scheme of ['light', 'dark'] as const) {
  test(`a person opens to what they said, with notes and This is me (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await mockCore(page);
    await mockMore(page);
    await page.goto('/people/');
    const list = page.getByRole('list', { name: 'People' });
    await list.getByRole('button', { name: /Lou/ }).click();
    const panel = page.getByRole('group', { name: 'About Lou' });
    const said = panel.getByRole('region', { name: 'What Lou said' });
    await expect(said.getByRole('heading', { level: 3 }).first()).toContainText('Pond committee');
    await expect(said.getByRole('link', { name: /^At 5:37 in Pond committee/ })).toHaveAttribute('href', '/meeting/?id=meeting-pond-committee&t=337');
    await panel.getByLabel('Notes about Lou').fill('Runs the seed swap.');
    await panel.getByLabel('This is me').check();
    expect(await moreCalls(page)).toContainEqual({ cmd: 'person_notes', args: { personId: 'person-lou', notes: 'Runs the seed swap.' } });
    expect(await moreCalls(page)).toContainEqual({ cmd: 'person_set_me', args: { personId: 'person-lou' } });
    await expect(list.getByRole('button', { name: /Lou \(you\)/ })).toBeVisible();
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/new-desktop-ae5b-person-${scheme}.png`, fullPage: true });
  });
}

test('people grouped by folder, merged, and a voice forgotten', async ({ page }) => {
  await mockCore(page);
  await mockMore(page);
  await page.goto('/people/');
  await page.getByLabel('Group by folder').check();
  await expect(page.getByRole('list', { name: 'People in Garden Club' }).getByRole('button')).toHaveText([/Lou/, /Priya/]);
  await expect(page.getByRole('list', { name: 'People in In no folder' }).getByRole('button')).toHaveText([/Sam/]);
  await page.getByLabel('Group by folder').uncheck();

  const list = page.getByRole('list', { name: 'People' });
  await list.getByRole('button', { name: /Lou/ }).click();
  const panel = page.getByRole('group', { name: 'About Lou' });
  await panel.getByRole('button', { name: 'Forget their voice' }).click();
  await panel.getByRole('button', { name: 'Forget', exact: true }).click();
  await expect(panel.getByText('Voice forgotten.')).toBeVisible();
  await expect(panel.getByRole('button', { name: 'Forget their voice' })).toHaveCount(0);

  await panel.getByLabel('Same person as').selectOption({ label: 'Priya' });
  await panel.getByRole('button', { name: 'Join them' }).click();
  expect(await moreCalls(page)).toContainEqual({ cmd: 'people_merge', args: { from: 'person-lou', into: 'person-priya' } });
  await expect(list.getByRole('button', { name: /Person|Lou/ })).toHaveCount(0);
  await expect(list.getByRole('button', { name: /Priya/ })).toContainText('3 meetings');
});

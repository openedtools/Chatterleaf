import { expect, test, type Page } from '@playwright/test';
import { mockCore } from './mock-core';
import { mockMore } from './mock-ae5b';
import { mockPeople, type PeopleOptions } from './mock-people';

// Promises (a prototype): everything anyone took on, and Before you meet.

const SHOTS = process.env.SHOTS_DIR;
const ready = async (page: Page, url: string, options: PeopleOptions = {}) => {
  await page.clock.setFixedTime(new Date('2026-12-01T10:00:00Z'));
  await mockCore(page);
  await mockMore(page);
  await mockPeople(page, options);
  await page.goto(url);
};

for (const scheme of ['light', 'dark'] as const) {
  test(`promises stand under who made them, yours first (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await ready(page, '/');
    await page.getByRole('navigation', { name: 'Library' }).getByRole('link', { name: 'Promises' }).click();
    await expect(page.getByRole('heading', { level: 2 }).filter({ hasText: /^(You|Lou|Priya)/ })).toHaveText([/^You/, /^Lou/, /^Priya/]);
    const lou = page.getByRole('region', { name: 'Lou', exact: true });
    await expect(lou).toContainText('Order the pond linerOverdue since Nov 13Pond committee 5:37');
    await expect(lou.getByRole('link', { name: 'Pond committee, at 5:37' })).toHaveAttribute('href', '/meeting/?id=meeting-pond-committee&t=337');
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/promises-${scheme}.png` });
  });

  test(`before you meet: both sides and the last decisions (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await ready(page, '/people/?id=person-lou');
    await page.getByRole('link', { name: 'Before you meet Lou' }).click();
    await expect(page.getByRole('button', { name: 'Lou', exact: true })).toHaveAttribute('aria-pressed', 'true');
    const theirs = page.getByRole('list', { name: 'What they promised' });
    await expect(theirs).toContainText('Order the pond liner');
    await expect(page.getByRole('list', { name: 'What you promised' })).toContainText('Send Lou the bench prices');
    await expect(page.getByText('Buy two benches for the pond.')).toBeVisible();
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/before-${scheme}.png` });
  });
}

test('a tick hides a promise, can be undone, and stays after a reload', async ({ page }) => {
  await ready(page, '/promises/');
  const box = page.getByRole('checkbox', { name: 'Order the pond liner' });
  await box.click();
  await expect(box).toHaveCount(0);
  await page.getByRole('button', { name: 'Undo' }).click();
  await expect(box).not.toBeChecked();
  await box.click();
  await page.reload();
  await expect(page.getByRole('checkbox', { name: 'Write the board note' })).toBeVisible();
  await expect(box).toHaveCount(0);
  await page.getByRole('checkbox', { name: 'Show done' }).check();
  await expect(box).toBeChecked();
});

test('only yours, and older ones on request', async ({ page }) => {
  await ready(page, '/promises/');
  await expect(page.getByText('Count the lily pads again')).toHaveCount(0);
  await page.getByRole('button', { name: '1 older one' }).click();
  await expect(page.getByText('Count the lily pads again')).toBeVisible();
  await page.getByLabel('Whose').selectOption('me');
  await expect(page.getByRole('checkbox', { name: 'Send Lou the bench prices' })).toBeVisible();
  await expect(page.getByRole('checkbox', { name: 'Write the board note' })).toHaveCount(0);
});

test('meeting several people asks for all of them, and a tick there can be taken back', async ({ page }) => {
  await ready(page, '/promises/?view=before&with=person-lou');
  await page.getByRole('button', { name: 'Priya', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Before you meet Lou and Priya' })).toBeVisible();
  await expect(page).toHaveURL(/with=person-lou,person-priya$/);
  const box = page.getByRole('checkbox', { name: 'Arrange the tap repair by the gate' });
  await box.check();
  await expect(box).toBeChecked();
  await box.uncheck();
  await expect(box).not.toBeChecked();
});

test('with no promises the page says where they come from', async ({ page }) => {
  await ready(page, '/promises/', { empty: true });
  await expect(page.getByText('Action items in summaries show here too.')).toBeVisible();
});

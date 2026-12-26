import { expect, test, type Page } from '@playwright/test';
import library from '../fixtures/library.json' with { type: 'json' };
import { mockCore } from './mock-core';
import { mockMore } from './mock-ae5b';
import { mockAe6 } from './mock-ae6';
import { mockPeople } from './mock-people';
import { mockSummaries } from './mock-summaries';

// The website's pictures of the computer app, from the app's own pages and made-up meetings.
// Skipped in a normal test run. To make them again:
//   SHOTS_DIR=/some/folder bunx playwright test site-pictures
// then turn each PNG into site/img/<name>.webp (cwebp -q 86).

const SHOTS = process.env.SHOTS_DIR;
const POND = '/meeting/?id=meeting-pond-committee';
test.use({ viewport: { width: 1200, height: 750 }, deviceScaleFactor: 1.5, colorScheme: 'light' });
test.skip(!SHOTS, 'only when pictures are asked for');

// The same made-up meeting as in the phone's picture. Changed in this file's own process only.
const LINES: [number, string, string, string][] = [
  [0, 'S1', 'Nora', "Let's start with the spring fair. Last year it clashed with the school play."],
  [95, 'S2', 'Sam', 'The first Saturday in May is free. I checked with the hall this morning.'],
  [260, 'S3', 'Priya', 'Then May it is. Where do we want the plant stall?'],
  [410, 'S1', 'Nora', 'By the gate. People see it on the way in, and again on the way out.'],
  [640, 'S2', 'Sam', 'Could we have some music this year? The choir might sing at noon.'],
  [905, 'S3', 'Priya', 'Lovely. I can order the seedlings by April 2. They need a few weeks to grow.'],
  [1180, 'S1', 'Nora', "And I'll book the village hall by Friday, in case it rains."],
  [1395, 'S2', 'Sam', "I'll ask the choir on Tuesday, when we practice."],
  [1610, 'S3', 'Priya', 'Do we charge at the gate this time?'],
  [1720, 'S1', 'Nora', 'No, keep it free, with a donation box by the stall.'],
  [2050, 'S2', 'Sam', 'We still need two more people to help set up.'],
  [2210, 'S1', 'Nora', "I'll put a note in the newsletter."],
];
const END = 2480;
const fair = library.meetings['meeting-pond-committee'];
Object.assign(fair, {
  title: 'Spring fair plan',
  created_at: '2026-12-14T18:00:00.000Z',
  length_s: END,
  notes_markdown: '- Village hall if it rains\n- Ask about music',
  summary_markdown: [
    'The committee settled the plan for the spring fair. It moves to the first Saturday in May, with the plant stall by the gate and music from noon.',
    '## Decisions', '- Hold the fair on Saturday, May 1\n- Put the plant stall by the gate\n- Keep entry free, with a donation box',
    '## Action items', '- [ ] **Nora Rivera**: Book the village hall in case of rain, by Friday\n- [ ] **Sam Lee**: Ask the choir to sing at noon, on Tuesday\n- [ ] **Priya Shah**: Order seedlings for the stall, by April 2',
  ].join('\n\n'),
  segments: LINES.map(([start, speaker_key, speaker_name, text], i) => ({ id: `line-${String(i).padStart(2, '0')}`, text, start, end: LINES[i + 1]?.[0] ?? END, speaker_key, speaker_name, edited_from: null })),
});
const row = library.listing.meetings.find((m) => m.id === fair.id)!;
Object.assign(row, { title: fair.title, created_at: fair.created_at, length_s: END });
const NAMES: Record<string, string> = { Lou: 'Nora Rivera', Sam: 'Sam Lee', Priya: 'Priya Shah' };
for (const p of library.people) p.name = NAMES[p.name] ?? p.name;

async function shoot(page: Page, name: string) {
  await page.addStyleTag({ content: 'nextjs-portal{display:none!important}*{caret-color:transparent!important}' });
  await page.mouse.move(0, 749);
  await page.waitForTimeout(1200);
  await page.screenshot({ path: `${SHOTS}/${name}.png` });
}

test('a meeting', async ({ page }) => {
  await mockCore(page); await mockMore(page); await mockAe6(page);
  await page.goto(POND);
  await expect(page.getByRole('region', { name: 'Transcript' })).toContainText('start with the spring fair');
  await shoot(page, 'desktop-meeting');
});

test('a question answered', async ({ page }) => {
  await mockCore(page); await mockMore(page); await mockAe6(page);
  await page.goto(POND);
  await page.getByRole('button', { name: 'Ask about this meeting' }).click();
  const box = page.getByRole('region', { name: 'Ask about this meeting' });
  await box.getByLabel('Ask about this meeting').fill('Who books the village hall?');
  await box.getByRole('button', { name: 'Ask', exact: true }).click();
  await page.evaluate(() => {
    const ask = (window as unknown as { __ask: { emit: (e: unknown) => void; calls: { askId: string }[] } }).__ask;
    ask.emit({ ask_id: ask.calls[0].askId, state: 'done', text: 'Nora does, by Friday, in case it rains [19:40].' });
  });
  await expect(box.getByRole('button', { name: 'Go to 19:40 in the transcript' })).toBeVisible();
  await box.scrollIntoViewIfNeeded();
  await shoot(page, 'desktop-ask');
});

test('who meets with whom', async ({ page }) => {
  await mockCore(page); await mockMore(page); await mockPeople(page, {});
  await page.goto('/people/?view=map');
  await expect(page.getByRole('link', { name: 'Alex Morgan, 3 meetings' })).toBeVisible();
  await page.getByRole('link', { name: 'Alex Morgan, 3 meetings' }).focus();
  await shoot(page, 'desktop-people');
});

test('the summary models', async ({ page }) => {
  await mockCore(page); await mockMore(page); await mockSummaries(page);
  await page.goto('/settings/?section=summaries');
  await page.getByRole('radio', { name: /Built-in model/ }).click();
  await page.getByRole('button', { name: /^Download/ }).first().scrollIntoViewIfNeeded();
  await page.mouse.move(850, 600);
  await page.mouse.wheel(0, 250);
  await shoot(page, 'desktop-models');
});

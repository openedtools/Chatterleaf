// Photographs the desktop app for the website, over a made-up library (the one the App Store
// pictures use). Nothing is real. Needs the dev server: in frontend, `pnpm dev`.
//   node site/screens.mjs <output folder>
import { createRequire } from 'node:module';
import { mkdirSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const { chromium } = createRequire(join(here, '../frontend/package.json'))('@playwright/test');
const to = resolve(process.argv[2] ?? 'screens');
mkdirSync(to, { recursive: true });

function library() {
  const day = (d) => `2026-12-${String(d).padStart(2, '0')}T15:00:00Z`;
  const folders = [['f1', 'Garden Club', 4], ['f2', 'Choir', 3], ['f3', 'Allotment', 3], ['f4', 'Book Group', 1]]
    .map(([id, name, meeting_count], i) => ({ id, name, meeting_count, created_at: `2026-0${i + 1}-05T09:00:00Z` }));
  const meetings = [
    ['m1', 'Spring fair plan', 'f1', 14], ['m2', 'Water tap repair', 'f1', 7], ['m3', 'Budget review', 'f1', 5], ['m4', 'Winter planting', 'f1', 3],
    ['m5', 'Winter concert', 'f2', 12], ['m6', 'Rehearsal plan', 'f2', 5], ['m7', 'New songbooks', 'f2', 2],
    ['m8', 'Shed rota', 'f3', 10], ['m9', 'Compost delivery', 'f3', 6], ['m10', 'Plot swaps', 'f3', 1], ['m11', 'Next book', 'f4', 9],
  ].map(([id, title, folder_id, d]) => ({ id, title, folder_id, created_at: day(d), updated_at: day(d) }));
  const names = { p1: 'Nora Rivera', p2: 'Sam Lee', p3: 'Priya Shah', p4: 'Jordan Patel', p5: 'Morgan Bell', p6: 'Robin Cole', p7: 'Theo Marsh', p8: 'Dana Wu', p9: 'Kit Olsen' };
  const of = { p1: [6, 'f1', 14], p2: [4, 'f1', 14], p3: [4, 'f1', 14], p4: [3, 'f2', 12], p5: [3, 'f2', 12], p6: [2, 'f2', 12], p7: [3, 'f1', 9], p8: [3, 'f3', 10], p9: [2, 'f3', 10] };
  const people = Object.entries(of).map(([id, [meeting_count, folder_id, d]]) => ({ id, name: names[id], meeting_count, folder_id, last_meeting_at: day(d) }));
  const lines = [
    ['S1', "Let's start with the spring fair. Last year it clashed with the school play."],
    ['S2', 'The first Saturday in May is free. I checked with the hall this morning.'],
    ['S3', 'Then May it is. Where do we want the plant stall?'],
    ['S1', 'By the gate. People see it on the way in, and again on the way out.'],
    ['S2', 'Could we have some music this year? The choir might sing at noon.'],
    ['S3', 'Lovely. I can order the seedlings by April 2. They need a few weeks to grow.'],
    ['S1', "And I'll book the village hall by Friday, in case it rains."],
    ['S2', "I'll ask the choir on Tuesday, before rehearsal."],
  ];
  const transcripts = lines.map(([speaker, text], i) => ({ id: `t${i}`, text, timestamp: `15:0${i}:00`, audio_start_time: i * 20, audio_end_time: i * 20 + 17, speaker, sequence_id: i }));
  const speakers = [['S1', 'p1', 3], ['S2', 'p2', 3], ['S3', 'p3', 2]].map(([speaker_key, person_id, segment_count]) => ({ speaker_key, person_id, person_name: names[person_id], segment_count }));
  const markdown = 'The committee settled the plan for the spring fair. It moves to the first Saturday in May, with the plant stall by the gate and music from noon.\n\n## Decisions\n\n- Hold the fair on Saturday, May 1\n- Put the plant stall by the gate\n- Keep entry free, with a donation box\n\n## Action items\n\n- Nora Rivera: book the village hall in case of rain, by Friday\n- Sam Lee: ask the choir to sing at noon, on Tuesday\n- Priya Shah: order seedlings for the stall, by April 2\n\n## Main points\n\n- Last year\'s date clashed with the school play\n- Two more volunteers are needed for setup';
  const link = (a, b, n) => ({ a, b, kind: 'met', meeting_ids: meetings.slice(0, n).map((m) => m.id) });
  const links = [link('p1', 'p2', 3), link('p1', 'p3', 3), link('p1', 'p4', 2), link('p1', 'p5', 2), link('p1', 'p6', 1), link('p1', 'p7', 1), link('p2', 'p3', 2), link('p2', 'p7', 2), link('p3', 'p7', 1), link('p4', 'p5', 3), link('p4', 'p6', 2), link('p5', 'p6', 1), link('p2', 'p8', 1), link('p8', 'p9', 2), link('p7', 'p8', 1), link('p2', 'p9', 1)];
  const find = (id) => meetings.find((m) => m.id === id) ?? meetings[0];
  let recording = false, t = 0;
  return {
    'plugin:app|version': () => '0.13.0',
    api_get_meetings: () => meetings,
    api_list_folders: () => folders,
    api_list_people: () => people,
    api_meeting_parts: () => [],
    api_latest_recorded_meeting: () => ({ id: 'm1', title: 'Spring fair plan', kind: null, transcript_only: false }),
    api_meeting_leaves: () => Object.fromEntries(meetings.map((m, i) => [m.id, [0, 1, 2, 3, 4, 5].map((k) => 80 + ((i * 173 + k * 211 + i * k * 97) % 480))])),
    api_get_meeting: ({ meetingId }) => ({ ...find(meetingId), transcripts }),
    api_get_meeting_metadata: ({ meetingId }) => ({ ...find(meetingId), folder_path: 'C:/Recordings/Spring fair plan' }),
    api_get_meeting_transcripts: () => ({ transcripts, total_count: transcripts.length, has_more: false }),
    api_get_meeting_speakers: () => speakers,
    api_get_speaker_suggestions: () => [],
    api_get_summary: ({ meetingId }) => ({ meeting_id: meetingId, status: 'completed', start: 'a1', end: day(14), data: { markdown }, error: null, meetingName: 'Spring fair plan' }),
    api_get_user_notes: () => null,
    api_ask_transcript: () => ({ answer: 'Nora does, by Friday, in case it rains [02:00].', citations: [{ label: '02:00', seconds: 120 }], answeredFrom: 'Answered from the whole transcript' }),
    api_people_map: () => ({
      people: people.map((p) => ({ id: p.id, name: p.name, meetings: p.meeting_count, is_me: false })), links, me: null,
      meetings, meetings_in_range: 11, meetings_without_names: 0, ambiguous_mentions: 0, unmatched_owners: [], lines_capped: false,
    }),
    is_recording: () => recording,
    get_recording_state: () => ({ is_recording: recording, is_paused: false, is_active: recording, recording_duration: recording ? 754 : null, active_duration: recording ? 754 : null }),
    api_recording_level: () => 0.25 + 0.35 * Math.abs(Math.sin((t += 0.45))),
    // The built-in summary models as models.rs lists them, and the guide's words for a 16 GB Mac
    builtin_ai_list_models: () => [
      ['qwen3.5:2b', 'Qwen 3.5 2B (Balanced)', 1221, 'Balanced Qwen 3.5 model for built-in summaries. Higher quality with modest local requirements.'],
      ['qwen3.5:4b', 'Qwen 3.5 4B (High Quality)', 2614, 'High-quality Qwen 3.5 model for built-in summaries. Best local Qwen option in the current lineup.'],
      ['gemma3:4b', 'Gemma 3 4B (Balanced)', 2374, 'Balanced model. Great quality/speed trade-off. Requires ~3.5GB RAM.'],
      ['gemma3:1b', 'Gemma 3 1B (Fast)', 1019, 'Fastest model. Runs on any hardware with ~1GB RAM. Good for quick summaries.'],
    ].map(([name, display_name, size_mb, description]) => ({ name, display_name, size_mb, description, context_size: 32768, gguf_file: '', status: { type: name === 'qwen3.5:4b' ? 'available' : 'not_downloaded' } })),
    api_naming_get_settings: () => ({ autoName: true, titleFormat: '{topic}' }),
    api_model_guide: () => ({
      machine: { appleSilicon: true, memoryGb: 16, cores: 10, nvidia: false, windows: false },
      recommendation: { model: 'qwen3.5:4b', label: 'Qwen 3.5 4B (High Quality)', reason: 'This Mac has Apple Silicon and 16 GB of memory, enough for the best built-in model.', otherOption: null },
    }),
    __start: () => { recording = true; },
  };
}

const browser = await chromium.launch();
async function open(url, colorScheme = 'light') {
  const page = await browser.newPage({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 2, colorScheme });
  await page.addInitScript({ path: join(here, '../frontend/tests/ui/mock-tauri.js') });
  await page.addInitScript(`(() => {
    const own = (${library.toString()})();
    const core = window.__TAURI_INTERNALS__, base = core.invoke.bind(core);
    core.invoke = async (c, a = {}) => {
      if (c === 'start_recording_with_devices_and_meeting') own.__start();
      return c in own ? own[c](a) : base(c, a);
    };
  })()`);
  await page.goto(`http://localhost:3118${url}`);
  await page.waitForLoadState('networkidle');
  await page.waitForTimeout(1200);
  return page;
}
const sidebar = async (page, folder) => {
  const show = page.getByRole('button', { name: 'Show meeting list' });
  if (await show.isVisible().catch(() => false)) await show.click();
  if (folder) await page.getByRole('complementary', { name: 'Meetings sidebar' }).locator('[aria-expanded]').filter({ hasText: new RegExp(`^${folder}`) }).first().click();
  await page.waitForTimeout(500);
};
const save = async (page, name) => { await page.screenshot({ path: join(to, `${name}.png`) }); await page.close(); };

let page = await open('/meeting-details?id=m1');
await sidebar(page);
await page.mouse.move(900, 640);
await page.waitForTimeout(3500);
// The "Summary completed" bar would cover the end of the summary
await page.getByText('Summary completed').evaluateAll((all) => all.forEach((p) => { for (let e = p; e && e !== document.body; e = e.parentElement) if (e.getBoundingClientRect().height < 90 && e.parentElement.getBoundingClientRect().height >= 90) { e.style.display = 'none'; break; } }));
await save(page, 'meeting');

page = await open('/meeting-details?id=m1');
await page.getByRole('button', { name: /Ask about this meeting/ }).first().click();
await page.getByPlaceholder(/Ask about this meeting/).fill('Who books the village hall?');
await page.getByRole('button', { name: 'Ask', exact: true }).click();
await page.waitForTimeout(4000);
await save(page, 'ask');

page = await open('/people?view=map');
await page.getByRole('button', { name: /Nora Rivera, 6 meetings/ }).focus();
await page.waitForTimeout(800);
await save(page, 'people');

page = await open('/settings?tab=models');
await page.getByRole('tab', { name: /Models/ }).click().catch(() => {});
await page.waitForTimeout(600);
await page.getByText('Which model suits this computer').evaluate((e) => e.scrollIntoView({ block: 'end' }));
await page.mouse.wheel(0, 190);
await page.waitForTimeout(500);
await save(page, 'models');

await browser.close();

// Stands in for the core's AE6 commands (meetings made, renamed and deleted; the meeting page's
// first look, pages, parts and audio; a summary changed by hand), on top of mock-core.ts and
// mock-ae5b.ts (call those first). `window.__ae6.calls` lists what was asked. Every name and path
// is made up.

import type { Page } from '@playwright/test';

type AudioView = { state: string; mode: string; retention: string | null; expires_at: string | null; deleted_at: string | null; finalized: boolean; has_folder: boolean; elsewhere: boolean };

export type Ae6Options = {
  /** The audio of a meeting, by id (otherwise kept, with a folder) */
  audio?: Record<string, Partial<AudioView>>;
  /** Continued parts, by meeting id */
  parts?: Record<string, { part: number; offset_s: number; started_at: string | null }[]>;
  /** A meeting with this many made-up lines, to read in pages */
  long?: number;
  /** Lines of one speaker close together, to read as a paragraph */
  paragraphs?: boolean;
  /** The pond meeting's notes */
  pondNotes?: string;
  /** How Delete answers: gone, or waiting while a file is in use */
  deleteAnswer?: 'gone' | 'waiting' | { kept: string[] };
  /** What Delete audio now finds */
  audioDelete?: 'deleted' | 'waiting' | 'shared' | 'outside';
  /** Each page of lines takes this long (ms), so a fast switch can be tried */
  pageDelay?: number;
};

export async function mockAe6(page: Page, options: Ae6Options = {}) {
  await page.addInitScript((o: Ae6Options) => {
    type Line = { id: string; text: string; start: number | null; end: number | null; speaker_key: string | null; speaker_name: string | null; edited_from?: string | null };
    type Meeting = Record<string, unknown> & { id: string; title: string; segments: Line[]; elsewhere: boolean; created_at: string | null };
    type Row = { id: string; title: string; created_at: string | null; folder_id: string | null; length_s: number | null; kind: string | null };
    const w = window as unknown as Record<string, unknown> & { __TAURI_INTERNALS__: { invoke: (cmd: string, args: Record<string, unknown>) => Promise<unknown> } };
    const inner = w.__TAURI_INTERNALS__.invoke;
    const calls: { cmd: string; args: unknown }[] = [];
    const made = new Map<string, Meeting>();
    const rows: Row[] = [];
    const gone = new Set<string>();
    const renamed = new Map<string, string>();
    const summaries = new Map<string, string>();
    const audio = new Map<string, AudioView>();
    let n = 0;
    w.__ae6 = { calls, renamed, gone };
    const audioOf = (id: string, m: Meeting | null): AudioView => {
      if (!audio.has(id)) {
        const fresh = made.has(id) && !(m?.segments.length ?? 0);
        audio.set(id, {
          state: fresh ? 'none' : 'present',
          mode: 'audio',
          retention: 'd7',
          expires_at: fresh ? null : '2027-01-08T12:00:00Z',
          deleted_at: null,
          finalized: !fresh,
          has_folder: !fresh,
          elsewhere: m?.elsewhere ?? false,
          ...(o.audio?.[id] ?? {}),
        });
      }
      return structuredClone(audio.get(id)!);
    };
    const longMeeting = (): Meeting => {
      const who = ['S1', 'S2', 'S3'];
      const names = ['Sam', 'Priya', 'Lou'];
      return {
        id: 'meeting-long',
        title: 'Long allotment meeting',
        created_at: '2026-11-20T09:00:00.000Z',
        length_s: (o.long ?? 0) * 6,
        elsewhere: false,
        kind: null,
        folder: null,
        summary_markdown: null,
        summary_status: null,
        summary_error: null,
        notes_markdown: null,
        decision_times: [],
        segments: Array.from({ length: o.long ?? 0 }, (_, i) => ({
          id: `long-${String(i).padStart(5, '0')}`,
          text: `Line ${i + 1} about the compost bays.`,
          start: i * 6,
          end: i * 6 + 5,
          speaker_key: who[i % 3],
          speaker_name: names[i % 3],
        })),
      };
    };
    if (o.long) made.set('meeting-long', longMeeting());
    const meetingOf = async (id: string): Promise<Meeting | null> => {
      if (gone.has(id)) return null;
      const m = made.get(id) ?? ((await inner('get_meeting', { id })) as Meeting | null);
      if (!m) return null;
      const out = structuredClone(m);
      if (renamed.has(id)) out.title = renamed.get(id)!;
      if (summaries.has(id)) out.summary_markdown = summaries.get(id)!;
      if (o.pondNotes && id === 'meeting-pond-committee') out.notes_markdown = o.pondNotes;
      if (o.paragraphs && id === 'meeting-pond-committee') {
        // Sam goes on: three lines close together (after "could you arrange the repair?")
        const at = out.segments.findIndex((l) => l.id === 'line-05');
        out.segments = [
          ...out.segments.slice(0, at + 1),
          { id: 'line-05b', text: 'The pond looks well this month.', start: 941, end: 945, speaker_key: 'S1', speaker_name: 'Sam' },
          { id: 'line-05c', text: 'The frogspawn is back, too.', start: 946, end: 950, speaker_key: 'S1', speaker_name: 'Sam' },
          ...out.segments.slice(at + 1).map((l) => (l.id === 'line-06' ? { ...l, start: 955 } : l)),
        ];
      }
      return out;
    };
    const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
    const answer = async (cmd: string, args: Record<string, unknown>): Promise<[unknown] | undefined> => {
      const id = (args.meetingId ?? args.id) as string;
      switch (cmd) {
        case 'list_meetings': {
          const l = (await inner(cmd, args)) as { meetings: Row[] };
          l.meetings = [...rows.filter((r) => !gone.has(r.id)), ...l.meetings.filter((m) => !gone.has(m.id))].map((m) => (renamed.has(m.id) ? { ...m, title: renamed.get(m.id)! } : m));
          return [l];
        }
        case 'get_meeting':
          return [await meetingOf(id)];
        case 'meeting_open': {
          const m = await meetingOf(id);
          if (!m) return [null];
          const first = (args.first as number | null) ?? 400;
          const total = m.segments.length;
          const shown = m.segments.slice(0, first);
          const last = shown[shown.length - 1];
          const next = total > first && last ? { start: last.start ?? 0, at: '', id: last.id } : null;
          return [{ meeting: { ...m, segments: shown }, total_lines: total, parts: o.parts?.[id] ?? [], audio: audioOf(id, m), next }];
        }
        case 'meeting_lines': {
          calls.push({ cmd, args });
          if (o.pageDelay) await sleep(o.pageDelay);
          const m = await meetingOf(id);
          if (!m) return [{ lines: [], next: null }];
          // After the cursor's line, as the core reads by the order key
          const after = args.after as { start: number; id: string };
          const from = m.segments.findIndex((l) => (l.start ?? 0) > after.start || ((l.start ?? 0) === after.start && l.id > after.id));
          const lines = from < 0 ? [] : m.segments.slice(from, from + (args.limit as number));
          const last = lines[lines.length - 1];
          return [{ lines, next: lines.length === args.limit && last ? { start: last.start ?? 0, at: '', id: last.id } : null }];
        }
        case 'meeting_create': {
          calls.push({ cmd, args });
          n += 1;
          const mid = `meeting-new-${n}`;
          const row: Row = { id: mid, title: args.title as string, created_at: new Date().toISOString(), folder_id: (args.folderId as string | null) ?? null, length_s: null, kind: null };
          rows.unshift(row);
          made.set(mid, {
            id: mid,
            title: row.title,
            created_at: row.created_at,
            length_s: null,
            elsewhere: false,
            kind: null,
            folder: null,
            summary_markdown: null,
            summary_status: null,
            summary_error: null,
            notes_markdown: null,
            decision_times: [],
            segments: [],
          });
          return [{ meeting: row, problem: null }];
        }
        case 'meeting_rename': {
          calls.push({ cmd, args });
          const t = String(args.title).trim().replace(/\s+/g, ' ');
          if (!t) throw new Error('Type a name for the meeting.');
          renamed.set(id, t);
          return [t];
        }
        case 'meeting_discard_empty': {
          calls.push({ cmd, args });
          const notes = (w.__ae5b as { notes?: Map<string, { markdown: string }> } | undefined)?.notes?.get(id)?.markdown ?? '';
          const empty = made.has(id) && !renamed.has(id) && !notes.trim() && (audio.get(id)?.has_folder ?? false) === false;
          if (empty) gone.add(id);
          return [empty];
        }
        case 'meeting_delete': {
          calls.push({ cmd, args });
          const m = await meetingOf(id);
          if (m?.elsewhere) throw new Error('This meeting was recorded on another device. Delete it there.');
          gone.add(id);
          return [o.deleteAnswer ?? 'gone'];
        }
        case 'meeting_audio':
          return [audioOf(id, await meetingOf(id))];
        case 'meeting_keep_audio': {
          calls.push({ cmd, args });
          const a = audioOf(id, await meetingOf(id));
          audio.set(id, { ...a, retention: 'keep', expires_at: null });
          return [audioOf(id, null)];
        }
        case 'meeting_delete_audio': {
          calls.push({ cmd, args });
          const result = o.audioDelete ?? 'deleted';
          const a = audioOf(id, await meetingOf(id));
          if (result === 'deleted') audio.set(id, { ...a, state: 'deleted', deleted_at: '2026-12-20T12:00:00Z' });
          if (result === 'waiting') audio.set(id, { ...a, expires_at: '2026-12-20T00:00:00Z', retention: 'off' });
          return [{ result, audio: audioOf(id, null) }];
        }
        case 'meeting_show_folder':
          calls.push({ cmd, args });
          return [null];
        case 'summary_save': {
          calls.push({ cmd, args });
          const md = String(args.markdown).trim();
          if (!md) throw new Error('A summary cannot be empty.');
          summaries.set(id, md);
          return [md];
        }
        default:
          return undefined;
      }
    };
    w.__TAURI_INTERNALS__.invoke = async (cmd, args) => {
      const mine = await answer(cmd, args ?? {});
      if (mine) return mine[0];
      return inner(cmd, args);
    };
  }, options);
}

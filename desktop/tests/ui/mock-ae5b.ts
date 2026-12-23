// The commands added in plan AE5b, answered in the browser beside mock-core.ts (which hands any
// command it does not know to `window.__more`). `window.__ae5b` lists what was asked and lets a
// test send events as the core would.

import type { Page } from '@playwright/test';

export type MoreOptions = {
  /** A first run: the welcome has not been gone through */
  firstRun?: boolean;
  /** Why Transcribe again is refused, by meeting id */
  againRefused?: Record<string, string>;
  /** The notes a meeting starts with, by meeting id */
  notes?: Record<string, { markdown: string; editable?: boolean; reason?: string | null }>;
  /** Who each meeting's speakers sound like, by meeting id */
  soundsLike?: Record<string, { speaker_key: string; person_id: string; name: string; strength: string; meetings: number; best: boolean }[]>;
};

export async function mockMore(page: Page, options: MoreOptions = {}) {
  await page.addInitScript((options: MoreOptions) => {
    type Line = { id: string; text: string; start: number | null; speaker_key: string | null; speaker_name: string | null };
    type Person = { id: string; name: string; meetings: number; last_met: string | null; is_me: boolean; notes?: string | null };
    type Core = {
      emit: (event: string, payload: unknown) => void;
      meetings: Record<string, Record<string, unknown> | undefined>;
      listing: { meetings: Record<string, unknown>[] };
      people: Person[];
    };
    const calls: { cmd: string; args: Record<string, unknown> }[] = [];
    const notes = new Map<string, { markdown: string; editable: boolean; reason: string | null }>();
    let core: Core | null = null;
    let lastImport: unknown = null;
    const notesOf = (id: string) => {
      if (!notes.has(id)) {
        const given = options.notes?.[id];
        notes.set(id, {
          markdown: given?.markdown ?? (core?.meetings[id]?.notes_markdown as string | null | undefined) ?? '',
          editable: given?.editable ?? true,
          reason: given?.reason ?? null,
        });
      }
      return notes.get(id)!;
    };
    (window as unknown as { __ae5b: unknown }).__ae5b = {
      calls,
      notes,
      emit: (event: string, payload: unknown) => {
        // The core's own view of the import going, as import_status answers it
        if (event === 'import' && (payload as { state: string }).state !== 'quit_asked') lastImport = payload;
        core?.emit(event, payload);
      },
      /** The file the chooser hands back (null: the person closed it) */
      pick: '/fictional/Recordings/Heron call.m4a' as string | null,
      /** Adds a meeting as an import would, copied from another */
      addMeeting: (id: string, title: string, like: string) => {
        if (!core) return;
        const from = core.meetings[like]!;
        core.meetings[id] = { ...structuredClone(from), id, title, summary_markdown: null, summary_status: null, notes_markdown: null };
        const row = core.listing.meetings.find((m) => m.id === like)!;
        core.listing.meetings.unshift({ ...structuredClone(row), id, title });
      },
    };
    const ae5b = (window as unknown as { __ae5b: { pick: string | null; copied: string[]; saveTo: string | null; folderPick: { path: string; cloud: string | null } | null } }).__ae5b;
    // The clipboard, kept for the test to read
    ae5b.copied = [];
    const DEFAULT_PLACE = { path: '/fictional/Chatterleaf/recordings', default: true, cloud: null as string | null, test_build: false };
    let place = { ...DEFAULT_PLACE };
    let onboarding = { completed: !options.firstRun, step: 1 };
    ae5b.folderPick = { path: '/fictional/Dropbox/Meetings', cloud: 'Dropbox' };
    ae5b.saveTo = 'Pond committee.md';
    Object.defineProperty(navigator, 'clipboard', { value: { writeText: async (t: string) => void ae5b.copied.push(t) }, configurable: true });
    (window as unknown as { __more: unknown }).__more = (cmd: string, args: Record<string, unknown>, c: Core): [unknown] | undefined => {
      core = c;
      const linesOf = (id: string) => (c.meetings[id]?.segments as Line[] | undefined) ?? [];
      switch (cmd) {
        case 'recording_set_transcript_only':
          calls.push({ cmd, args });
          return [null];
        case 'recording_set_live_preview':
        case 'recording_set_keep_model_ready':
          calls.push({ cmd, args });
          return [null];
        case 'import_pick':
          return [ae5b.pick];
        case 'import_file':
          calls.push({ cmd, args });
          return [`job-${calls.filter((c) => c.cmd === 'import_file').length}`];
        case 'import_again': {
          calls.push({ cmd, args });
          const refused = options.againRefused?.[args.meetingId as string];
          if (refused) throw new Error(refused);
          return ['job-2'];
        }
        case 'import_cancel':
          calls.push({ cmd, args });
          return [null];
        case 'import_status':
          return [lastImport];
        case 'import_stop_and_quit':
          calls.push({ cmd, args });
          return [null];
        case 'onboarding_get':
          return [{ ...onboarding }];
        case 'onboarding_set':
          calls.push({ cmd, args });
          onboarding = { completed: Boolean(args.completed), step: Number(args.step) };
          return [{ ...onboarding }];
        case 'recordings_folder':
          return [structuredClone(place)];
        case 'recordings_folder_pick':
          return [ae5b.folderPick];
        case 'recordings_folder_set': {
          calls.push({ cmd, args });
          const path = args.path as string | null;
          place = path ? { path, default: false, cloud: /dropbox/i.test(path) ? 'Dropbox' : null, test_build: false } : { ...DEFAULT_PLACE };
          return [structuredClone(place)];
        }
        case 'copy_save_file':
          calls.push({ cmd, args });
          return [ae5b.saveTo];
        case 'copy_save_each':
          calls.push({ cmd, args });
          return [ae5b.saveTo ? String(args.folder) : null];
        case 'notes_get':
          return [structuredClone(notesOf(args.meetingId as string))];
        case 'notes_save': {
          calls.push({ cmd, args });
          const n = notesOf(args.meetingId as string);
          if (!n.editable) throw new Error(n.reason ?? 'These notes cannot be edited here.');
          // As the core merges: lines added since `was` that the text lacks are kept after it
          const text = String(args.text);
          const was = args.was == null ? '' : String(args.was);
          if (was !== n.markdown) {
            const seen = new Set([...was.split('\n'), ...text.split('\n')].map((l) => l.trim()));
            const added = n.markdown.split('\n').filter((l) => l.trim() && !seen.has(l.trim()));
            n.markdown = added.length ? `${text.replace(/\n+$/, '')}\n${added.join('\n')}` : text;
          } else n.markdown = text;
          return [structuredClone(n)];
        }
        case 'notes_pending':
        case 'notes_flushed': {
          calls.push({ cmd, args });
          return [null];
        }
        case 'notes_add_answer': {
          calls.push({ cmd, args });
          const n = notesOf(args.meetingId as string);
          const add = `**Ask (AI generated):** ${String(args.question).trim()}\n\n${String(args.answer).trim()}`;
          n.markdown = n.markdown ? `${n.markdown}\n\n${add}` : add;
          return [structuredClone(n)];
        }
        // Speakers and people (AE5b)
        case 'speaker_remove': {
          calls.push({ cmd, args });
          for (const l of linesOf(args.meetingId as string)) if (l.speaker_key === args.key) Object.assign(l, { speaker_key: null, speaker_name: null });
          return [null];
        }
        case 'speaker_merge': {
          calls.push({ cmd, args });
          const lines = linesOf(args.meetingId as string);
          const name = lines.find((l) => l.speaker_key === args.into)?.speaker_name ?? lines.find((l) => l.speaker_key === args.from)?.speaker_name ?? null;
          for (const l of lines) if (l.speaker_key === args.from || l.speaker_key === args.into) Object.assign(l, { speaker_key: args.into, speaker_name: name });
          return [null];
        }
        case 'speaker_split': {
          calls.push({ cmd, args });
          const lines = linesOf(args.meetingId as string);
          const chosen = lines.find((l) => l.id === args.lineId)!;
          const next = `S${Math.max(0, ...lines.map((l) => Number(l.speaker_key?.slice(1)) || 0)) + 1}`;
          const moved = lines.filter((l) => l.speaker_key === chosen.speaker_key && (l.start ?? 0) >= (chosen.start ?? 0));
          for (const l of moved) Object.assign(l, { speaker_key: next, speaker_name: null });
          return [[next, moved.length]];
        }
        case 'speaker_suggestions':
          calls.push({ cmd, args });
          return [options.soundsLike?.[args.meetingId as string] ?? []];
        case 'people_merge': {
          calls.push({ cmd, args });
          const from = c.people.find((p) => p.id === args.from)!;
          const into = c.people.find((p) => p.id === args.into)!;
          into.meetings += from.meetings;
          into.is_me ||= from.is_me;
          c.people.splice(c.people.indexOf(from), 1);
          for (const m of Object.values(c.meetings)) for (const l of (m?.segments as Line[] | undefined) ?? []) if (l.speaker_name === from.name) l.speaker_name = into.name;
          return [null];
        }
        case 'person_set_me': {
          calls.push({ cmd, args });
          for (const p of c.people) p.is_me = p.id === args.personId;
          return [null];
        }
        case 'person_notes': {
          calls.push({ cmd, args });
          c.people.find((p) => p.id === args.personId)!.notes = String(args.notes).trim() ? String(args.notes) : null;
          return [null];
        }
        case 'person_forget_voice':
          calls.push({ cmd, args });
          return [1];
        case 'person_page': {
          const p = c.people.find((x) => x.id === args.personId);
          if (!p) return [null];
          // Newest meeting first, as the core reads them
          const newest = Object.values(c.meetings).sort((a, b) => String(b?.created_at ?? '').localeCompare(String(a?.created_at ?? '')));
          const lines = newest.flatMap((m) =>
            ((m?.segments as Line[] | undefined) ?? [])
              .filter((l) => l.speaker_name === p.name)
              .map((l) => ({ line_id: l.id, meeting_id: m!.id, meeting_title: m!.title, meeting_created_at: m!.created_at ?? null, text: l.text, start: l.start ?? 0 })),
          );
          return [{ id: p.id, name: p.name, notes: p.notes ?? null, is_me: p.is_me, elsewhere: false, voice: p.id === 'person-lou', lines }];
        }
        case 'people_folders':
          return [c.people.map((p) => ({ person_id: p.id, folder_id: p.id === 'person-sam' ? null : 'folder-garden-club' }))];
        default:
          return undefined;
      }
    };
  }, options);
}

/** Everything copied to the clipboard, in order */
export async function copied(page: Page): Promise<string[]> {
  return page.evaluate(() => (window as unknown as { __ae5b: { copied: string[] } }).__ae5b.copied);
}

/** What the AE5b commands were asked, in order */
export async function moreCalls(page: Page): Promise<{ cmd: string; args: Record<string, unknown> }[]> {
  return page.evaluate(() => (window as unknown as { __ae5b: { calls: { cmd: string; args: Record<string, unknown> }[] } }).__ae5b.calls);
}

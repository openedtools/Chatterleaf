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
};

export async function mockMore(page: Page, options: MoreOptions = {}) {
  await page.addInitScript((options: MoreOptions) => {
    type Core = {
      emit: (event: string, payload: unknown) => void;
      meetings: Record<string, Record<string, unknown> | undefined>;
      listing: { meetings: Record<string, unknown>[] };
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
      switch (cmd) {
        case 'recording_set_transcript_only':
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

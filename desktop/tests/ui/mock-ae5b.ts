// The commands added in plan AE5b, answered in the browser beside mock-core.ts (which hands any
// command it does not know to `window.__more`). `window.__ae5b` lists what was asked and lets a
// test send events as the core would.

import type { Page } from '@playwright/test';

export type MoreOptions = {
  /** The notes a meeting starts with, by meeting id */
  notes?: Record<string, { markdown: string; editable?: boolean; reason?: string | null }>;
};

export async function mockMore(page: Page, options: MoreOptions = {}) {
  await page.addInitScript((options: MoreOptions) => {
    type Core = { emit: (event: string, payload: unknown) => void; meetings: Record<string, { notes_markdown?: string | null; title?: string } | undefined> };
    const calls: { cmd: string; args: Record<string, unknown> }[] = [];
    const notes = new Map<string, { markdown: string; editable: boolean; reason: string | null }>();
    let core: Core | null = null;
    const notesOf = (id: string) => {
      if (!notes.has(id)) {
        const given = options.notes?.[id];
        notes.set(id, {
          markdown: given?.markdown ?? core?.meetings[id]?.notes_markdown ?? '',
          editable: given?.editable ?? true,
          reason: given?.reason ?? null,
        });
      }
      return notes.get(id)!;
    };
    (window as unknown as { __ae5b: unknown }).__ae5b = {
      calls,
      notes,
      emit: (event: string, payload: unknown) => core?.emit(event, payload),
    };
    (window as unknown as { __more: unknown }).__more = (cmd: string, args: Record<string, unknown>, c: Core): [unknown] | undefined => {
      core = c;
      switch (cmd) {
        case 'recording_set_transcript_only':
          calls.push({ cmd, args });
          return [null];
        case 'notes_get':
          return [structuredClone(notesOf(args.meetingId as string))];
        case 'notes_save': {
          calls.push({ cmd, args });
          const n = notesOf(args.meetingId as string);
          if (!n.editable) throw new Error(n.reason ?? 'These notes cannot be edited here.');
          n.markdown = String(args.text).replace(/^\n+|\n+$/g, '');
          return [structuredClone(n)];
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

/** What the AE5b commands were asked, in order */
export async function moreCalls(page: Page): Promise<{ cmd: string; args: Record<string, unknown> }[]> {
  return page.evaluate(() => (window as unknown as { __ae5b: { calls: { cmd: string; args: Record<string, unknown> }[] } }).__ae5b.calls);
}

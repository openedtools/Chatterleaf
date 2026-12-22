// Parity, the recording package's commands, on top of mock-core.ts and mock-ae5b.ts (call those
// first). `window.__parity.calls` lists what was asked. Every name and path is made up.

import type { Page } from '@playwright/test';

export type RecordingMock = {
  latest?: { id: string; title: string } | null;
  /** The speech model is Whisper, which is told the language */
  whisper?: boolean;
  outputs?: { name: string; default: boolean }[];
  output?: string | null;
  /** The computer has a daily check (Windows), and whether it is there now */
  daily?: { on: boolean };
  lists?: { unmanaged?: unknown[]; kept_by_rules?: unknown[]; past_but_kept?: unknown[]; pending?: unknown[] };
  /** The chosen recordings folder is away */
  folderMissing?: boolean;
  /** Said by the start of a recording */
  startProblem?: string;
  /** Pictures already in notes: line to data address */
  pictures?: Record<string, string>;
  /** Why the core refuses a dropped file */
  dropRefused?: string;
  levelsRefused?: string;
  /** Saving takes until `window.__parity.finishSaving()` */
  slowStop?: boolean;
};

export const PIXEL = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';

export async function mockRecording(page: Page, options: RecordingMock = {}) {
  await page.addInitScript(
    ({ o, pixel }: { o: RecordingMock; pixel: string }) => {
      type Args = Record<string, unknown>;
      const w = window as unknown as Record<string, unknown> & { __TAURI_INTERNALS__: { invoke: (cmd: string, args: Args) => Promise<unknown> } };
      const inner = w.__TAURI_INTERNALS__.invoke;
      const calls: { cmd: string; args: Args }[] = [];
      const pictures: Record<string, string> = { ...o.pictures };
      const state = { output: o.output ?? null, on: o.daily?.on ?? false };
      let finish: () => void = () => {};
      w.__parity = { calls, finishSaving: () => finish() };
      const add = () => {
        const line = `[image pic${Object.keys(pictures).length + 1}]`;
        pictures[line] = pixel;
        return line;
      };
      const answer = async (cmd: string, args: Args): Promise<[unknown] | undefined> => {
        switch (cmd) {
          case 'latest_recording':
            return [o.latest ?? null];
          case 'recording_set_language':
          case 'levels_stop':
            calls.push({ cmd, args });
            return [null];
          case 'levels_start':
            calls.push({ cmd, args });
            if (o.levelsRefused) throw o.levelsRefused;
            return [null];
          case 'recording_set_output':
            calls.push({ cmd, args });
            state.output = args.name as string | null;
            return [null];
          case 'recorder_overview':
            return [{ ...((await inner(cmd, args)) as object), outputs: o.outputs ?? [], output: state.output }];
          case 'recording_start': {
            const live = (await inner(cmd, args)) as object;
            return [o.startProblem ? { ...live, problems: [o.startProblem] } : live];
          }
          case 'recording_stop':
            if (o.slowStop) await new Promise<void>((done) => (finish = done));
            return undefined;
          case 'speech_models': {
            if (!o.whisper) return undefined;
            return [{ ...((await inner(cmd, args)) as object), engine: 'whisper' }];
          }
          case 'recordings_folder':
            if (!o.folderMissing) return undefined;
            return [{ path: '/made/up/Away drive/Meetings', default: false, cloud: null, test_build: false, missing: true }];
          case 'storage_lists':
            calls.push({ cmd, args });
            return [{ unmanaged: [], kept_by_rules: [], past_but_kept: [], pending: [], ...o.lists }];
          case 'daily_check':
            calls.push({ cmd, args });
            if (o.daily && args.on !== null) state.on = Boolean(args.on);
            return [{ available: !!o.daily, on: state.on }];
          case 'notes_add_picture':
            // The size only: a picture's bytes would fill the list
            calls.push({ cmd, args: { meetingId: args.meetingId, size: String(args.data).length } });
            return [add()];
          case 'notes_add_picture_file':
            calls.push({ cmd, args });
            if (o.dropRefused) throw o.dropRefused;
            return [add()];
          case 'notes_picture':
            return [pictures[args.line as string] ?? null];
          default:
            return undefined;
        }
      };
      w.__TAURI_INTERNALS__.invoke = async (cmd, args) => {
        const mine = await answer(cmd, args);
        return mine ? mine[0] : inner(cmd, args);
      };
    },
    { o: options, pixel: PIXEL },
  );
}

/** What this package's commands were asked, in order */
export async function parityCalls(page: Page): Promise<{ cmd: string; args: Record<string, unknown> }[]> {
  return page.evaluate(() => (window as unknown as { __parity: { calls: { cmd: string; args: Record<string, unknown> }[] } }).__parity.calls);
}

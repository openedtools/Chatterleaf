// Stands in for the core's speaker detection commands (plan AE6, work package 5), on top of
// mock-core.ts and mock-ae5b.ts (call those first): it answers its own commands and hands the rest
// to the `window.__more` already there. `window.__speakers.calls` lists what was asked.

import type { Page } from '@playwright/test';

export type SpeakersMock = {
  /** The speaker model is on disk already */
  installed?: boolean;
  /** Why a meeting's audio cannot be used, by meeting id */
  reasons?: Record<string, string>;
  /** Detection already going when the dialog opens: over after this many looks */
  goingFor?: number;
  /** "Detect speakers when a recording ends" is on */
  detectOnSave?: boolean;
};

export async function mockSpeakers(page: Page, options: SpeakersMock = {}) {
  await page.addInitScript((o: SpeakersMock) => {
    type Line = { id: string; speaker_key: string | null; speaker_name: string | null };
    type Core = { emit: (event: string, payload: unknown) => void; meetings: Record<string, Record<string, unknown> | undefined> };
    type More = (cmd: string, args: Record<string, unknown>, core: Core) => [unknown] | undefined;
    const w = window as unknown as { __more?: More; __speakers: unknown };
    const before = w.__more;
    const calls: { cmd: string; args: Record<string, unknown> }[] = [];
    const model = { id: 'speaker-voices', label: 'Speaker model', note: 'Tells one voice from another, to find who spoke each line.', size: 26_534_365, state: o.installed ? 'installed' : 'missing', downloading: false };
    let detectOnSave = !!o.detectOnSave;
    let going = o.goingFor ?? 0;
    w.__speakers = { calls };
    const later = (ms: number, then: () => void) => new Promise<void>((done) => setTimeout(() => (then(), done()), ms));
    w.__more = (cmd, args, c) => {
      const lines = () => (c.meetings[args.meetingId as string]?.segments as Line[] | undefined) ?? [];
      switch (cmd) {
        case 'speaker_detection':
          calls.push({ cmd, args });
          return [{ models: [structuredClone(model)], reason: o.reasons?.[args.meetingId as string] ?? null, has_speakers: lines().some((l) => l.speaker_key), running: going-- > 0 ? { meeting_id: args.meetingId, step: 'measuring', done: 1, total: 11 } : null, detect_on_save: detectOnSave }];
        case 'speaker_models':
          return [{ models: [structuredClone(model)], detect_on_save: detectOnSave }];
        case 'speaker_model_download':
          calls.push({ cmd, args });
          model.downloading = true;
          void later(150, () => c.emit('speaker-model-download', { model: model.id, state: 'downloading', done: model.size / 2, total: model.size, message: null })).then(() =>
            later(250, () => {
              model.downloading = false;
              model.state = 'installed';
              c.emit('speaker-model-download', { model: model.id, state: 'ready', done: model.size, total: model.size, message: null });
            }),
          );
          return [null];
        case 'speaker_model_cancel':
          calls.push({ cmd, args });
          model.downloading = false;
          return [null];
        case 'speakers_set_detect_on_save':
          calls.push({ cmd, args });
          detectOnSave = args.on as boolean;
          return [null];
        case 'speakers_detect_stop':
          calls.push({ cmd, args });
          return [null];
        case 'speakers_detect': {
          calls.push({ cmd, args });
          const id = args.meetingId as string;
          const all = lines();
          const progress = (step: string, done: number, total: number) => c.emit('speaker-detection', { meeting_id: id, step, done, total });
          return [
            (async () => {
              progress('reading', 0, 0);
              await later(200, () => progress('measuring', Math.ceil(all.length / 2), all.length));
              await later(400, () => progress('grouping', 0, 0));
              await later(100, () => {
                // Two voices taking turns, unnamed: the names did not match
                all.forEach((l, i) => Object.assign(l, { speaker_key: i % 2 ? 'S2' : 'S1', speaker_name: null }));
                c.emit('speakers-detected', id);
              });
              return { speakers: 2, lines_labeled: all.length, lines_total: all.length };
            })(),
          ];
        }
        case 'speaker_two_people': {
          calls.push({ cmd, args });
          const all = lines();
          const theirs = all.filter((l) => l.speaker_key === args.key);
          const next = `S${Math.max(0, ...all.map((l) => Number(l.speaker_key?.slice(1)) || 0)) + 1}`;
          const moved = theirs.filter((_, i) => i % 2 === 1);
          moved.forEach((l) => Object.assign(l, { speaker_key: next, speaker_name: null }));
          return [later(300, () => c.emit('speakers-detected', args.meetingId)).then(() => ({ new_key: next, moved: moved.length }))];
        }
        default:
          return before?.(cmd, args, c);
      }
    };
  }, options);
}

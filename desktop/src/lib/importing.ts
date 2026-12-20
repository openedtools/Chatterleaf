// Importing an audio file, and transcribing a meeting again, through the core (plan AE5b). One
// job runs at a time; the core says how it goes through the `import` event.

import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type { StartOptions } from './recording';

export type ImportEvent =
  | { state: 'reading'; job: string; title: string }
  | { state: 'transcribing'; job: string; title: string; done: number }
  | { state: 'done'; job: string; title: string; meeting_id: string; lines: number }
  | { state: 'failed'; job: string; title: string; message: string }
  | { state: 'cancelled'; job: string; title: string }
  /** Quitting was asked while a file is imported */
  | { state: 'quit_asked' };

/** The kinds of file either app imports */
export const AUDIO_EXTENSIONS = ['mp4', 'm4a', 'wav', 'mp3', 'flac', 'ogg', 'aac', 'mkv', 'webm', 'wma'];

export const isAudioFile = (path: string) => AUDIO_EXTENSIONS.includes(path.split('.').pop()?.toLowerCase() ?? '');

export const pickAudioFile = () => invoke<string | null>('import_pick');
export const importFile = (path: string, folderId: string | null, options?: StartOptions) => invoke<string>('import_file', { path, folderId, options: options ?? null });
export const transcribeAgain = (meetingId: string, options?: StartOptions) => invoke<string>('import_again', { meetingId, options: options ?? null });
export const cancelImport = () => invoke<void>('import_cancel');
export const importStatus = () => invoke<ImportEvent | null>('import_status');
export const stopImportAndQuit = () => invoke<void>('import_stop_and_quit');

export function onImport(handler: (e: ImportEvent) => void): Promise<UnlistenFn> {
  return listen<ImportEvent>('import', (e) => handler(e.payload));
}

/** True once a job has ended, one way or another */
export const ended = (e: ImportEvent | null) => e?.state === 'done' || e?.state === 'failed' || e?.state === 'cancelled';

/** True while a job is going */
export const importing = (e: ImportEvent | null) => e?.state === 'reading' || e?.state === 'transcribing';

/** What the strip says */
export function importLine(e: ImportEvent): string {
  switch (e.state) {
    case 'reading':
      return `Reading ${e.title}`;
    case 'transcribing':
      return `Transcribing ${e.title}: ${Math.floor(e.done * 100)}%`;
    case 'done':
      return e.lines === 0 ? `${e.title} is ready. No speech was found in it.` : `${e.title} is ready.`;
    case 'failed':
      return e.message;
    case 'cancelled':
      return 'Import stopped. Nothing was kept.';
    case 'quit_asked':
      return 'A file is being imported. Stop it and quit? Nothing of it is kept.';
  }
}

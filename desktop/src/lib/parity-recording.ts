// Parity: the recording package's own commands, and the small plain rules behind its screens
// (kept out of the components so they can be unit tested).

import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { SyncPreview, SyncStatus } from './connections';

// ===== Home =====

/** The most recent recording made on this computer, when more can be recorded onto it */
export type Latest = { id: string; title: string };
export const latestRecording = () => invoke<Latest | null>('latest_recording');

const plural = (n: number, one: string) => `${n} ${n === 1 ? one : `${one}s`}`;

/** A folder worth offering on Home: one found in iCloud Drive while sync was never set up, or the
 *  iPhone's library in iCloud while this computer syncs with another folder */
export function offered(s: SyncStatus | null, declined: string | null): string | null {
  if (!s) return null;
  const folder = s.enabled ? s.icloud_folder : s.folder ? null : s.suggested_folder;
  return folder && folder !== declined ? folder : null;
}

/** What joining would do, said before anything changes (F-SYNC-11) */
export function offerWords(p: SyncPreview): string {
  const parts = [`adds ${plural(p.to_add, 'meeting')} to this computer`, `shares ${plural(p.to_share, 'meeting')} from it`];
  if (p.to_combine > 0) parts.push(`makes ${plural(p.to_combine, 'folder')} with the same name into one`);
  return `Joining it ${parts.slice(0, -1).join(', ')} and ${parts.at(-1)}.`;
}

export const OFFER_KEY = 'chatterleaf.libraryOffer.declined';

// ===== While recording =====

/** The language of the recording going on, from its next words; null lets the model find it */
export const setRecordingLanguage = (language: string | null) => invoke<void>('recording_set_language', { language });

// ===== Settings: devices and the sound check =====

/** The output whose sound is recorded; null for the computer's default */
export const setOutput = (name: string | null) => invoke<void>('recording_set_output', { name });

/** The loudest sample since the last reading, 0 to 1; null for a device that is not open */
export type Reading = { microphone: number | null; system: number | null; ended: boolean };
export const levelsStart = () => invoke<void>('levels_start');
export const levelsStop = () => invoke<void>('levels_stop');
export const onLevels = (handler: (r: Reading) => void) => listen<Reading>('audio-levels', (e) => handler(e.payload));

/** How far a level fills its line, 0 to 100: in decibels, as loudness is heard, from -60 up */
export function filled(peak: number | null): number {
  if (!peak || peak <= 0) return 0;
  return Math.round(Math.min(100, Math.max(0, ((20 * Math.log10(peak) + 60) / 60) * 100)));
}

export function levelWords(peak: number | null): string {
  if (peak === null) return 'Not open';
  const f = filled(peak);
  return f < 10 ? 'Silent' : f < 45 ? 'Quiet' : f < 97 ? 'Good' : 'Very loud';
}

// ===== Storage =====

export type Kept = { id: string; title: string; why: string };
export type StorageLists = { unmanaged: { name: string; bytes: number }[]; kept_by_rules: Kept[]; past_but_kept: Kept[]; pending: Kept[] };
export const storageLists = () => invoke<StorageLists>('storage_lists');

export type DailyCheck = { available: boolean; on: boolean };
/** Windows' daily audio check as it is; with `on`, made or removed first */
export const dailyCheck = (on: boolean | null = null) => invoke<DailyCheck>('daily_check', { on });

// ===== Pictures in notes =====

/** Adds a picture (base64) to the meeting's pictures; returns the line that stands for it */
export const addNotePicture = (meetingId: string, data: string) => invoke<string>('notes_add_picture', { meetingId, data });
/** The same for a file dropped on the window, read by the core */
export const addNotePictureFile = (meetingId: string, path: string) => invoke<string>('notes_add_picture_file', { meetingId, path });
/** The picture a line names, as a data address; null when its file is not there */
export const notePicture = (meetingId: string, line: string) => invoke<string | null>('notes_picture', { meetingId, line });

const PICTURE_LINE = /^\s*(\[image [a-z0-9]{1,8}\])\s*$/;

/** The lines of a note that stand for pictures, in order, each once */
export function pictureLines(text: string): string[] {
  const found = text.split('\n').flatMap((l) => PICTURE_LINE.exec(l)?.[1] ?? []);
  return [...new Set(found)];
}

/** The note as a copy says it: `[image]`, and nothing that names a file */
export function withoutPictures(text: string): string {
  return text
    .split('\n')
    .map((l) => (PICTURE_LINE.test(l) ? l.replace(/\[image [a-z0-9]{1,8}\]/, '[image]') : l))
    .join('\n');
}

/** The text with a line of its own put in after the line the cursor is on, and the new cursor */
export function withLine(text: string, at: number, line: string): { text: string; at: number } {
  const end = text.indexOf('\n', at);
  const stop = end < 0 ? text.length : end;
  const start = text.lastIndexOf('\n', stop - 1) + 1;
  // An empty line is used itself
  const empty = !text.slice(start, stop).trim();
  const before = empty ? text.slice(0, start) : `${text.slice(0, stop)}\n`;
  const after = end < 0 ? '\n' : text.slice(stop);
  return { text: `${before}${line}${after}`, at: before.length + line.length + 1 };
}

/** The text without a picture's line */
export const withoutLine = (text: string, line: string) =>
  text
    .split('\n')
    .filter((l) => l.trim() !== line)
    .join('\n');

export const MOST_BYTES = 20 * 1024 * 1024;
export const PICTURE_KINDS = ['image/png', 'image/jpeg', 'image/gif', 'image/webp'];

/** Why a file cannot go into notes, or null. The core looks at the file itself as well. */
export function refusal(file: { type: string; size: number }): string | null {
  if (!PICTURE_KINDS.includes(file.type)) return 'Only PNG, JPEG, GIF and WebP pictures can go into notes.';
  if (file.size > MOST_BYTES) return 'That picture is larger than 20 MB, which is the most a note can hold.';
  return null;
}

/** Files that look like pictures, of any kind: the notes take them, or say why not */
export const looksLikePicture = (path: string) => /\.(png|jpe?g|gif|webp|heic|heif|tiff?|bmp|svg|avif)$/i.test(path);

/** The open notes editors, newest last: a picture dropped on the window goes to the newest */
const takers: ((paths: string[]) => void)[] = [];
export function takePictures(taker: (paths: string[]) => void): () => void {
  takers.push(taker);
  return () => {
    const at = takers.indexOf(taker);
    if (at >= 0) takers.splice(at, 1);
  };
}
export const pictureTaker = (): ((paths: string[]) => void) | null => takers.at(-1) ?? null;

// The model downloads shown in the corner of the window: a plain reducer over the core's download
// events, for speech models and speaker models alike.

import type { DownloadEvent } from './types';

export type Toast = {
  model: string;
  /** Which command stops or starts it again */
  kind: 'speech' | 'speaker';
  state: 'downloading' | 'ready' | 'failed';
  /** 0 to 1 */
  share: number;
  message: string | null;
  /** Put away by the person; comes back only if it fails or is ready */
  hidden: boolean;
};

export function takeDownload(all: Toast[], kind: Toast['kind'], e: DownloadEvent): Toast[] {
  const before = all.find((t) => t.model === e.model);
  const rest = all.filter((t) => t.model !== e.model);
  if (e.state === 'cancelled') return rest;
  const share = e.state === 'ready' ? 1 : e.total ? Math.min(1, e.done / e.total) : 0;
  // A new try after a failure shows again
  const hidden = e.state === 'downloading' && before?.state === 'downloading' && before.hidden;
  const now: Toast = { model: e.model, kind, state: e.state, share, message: e.message ?? null, hidden };
  return before ? all.map((t) => (t.model === e.model ? now : t)) : [...all, now];
}

/** What it says; the percent is left to the bar, so a screen reader is not told each one */
export function toastText(t: Toast, label: string): string {
  if (t.state === 'ready') return `${label} is ready.`;
  if (t.state === 'failed') return `${label} was not downloaded.`;
  return `Downloading ${label}`;
}

/** Pages that show the download themselves, or that stay calm: no toast there */
export function toastsWanted(path: string, section: string | null): boolean {
  if (path.startsWith('/welcome') || path.startsWith('/record')) return false;
  return !(path.startsWith('/settings') && section === 'transcription');
}

// The recorder as the window sees it: the commands, the `recording` event, and a plain reducer
// that keeps the live recording's state from the events (kept out of the components so it can be
// unit tested).

import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

export type Phase = 'recording' | 'paused' | 'saving' | 'saved';

/** What the sidebar calls a recording under way */
export function phaseName(phase: Phase): string {
  return phase === 'paused' ? 'Paused' : phase === 'saving' ? 'Saving' : 'Recording';
}

export type LiveLine = { id: string; text: string; start: number; end: number; side: string | null; /** How sure the model was, 0 to 1, when it says */ confidence?: number | null };

export type Snapshot = {
  phase: Phase;
  meeting_id: string;
  title: string;
  folder: string;
  seconds: number;
  lines: LiveLine[];
  model: 'loading' | 'ready' | 'failed' | string;
  model_message: string | null;
  microphone: string | null;
  system_audio: string | null;
  bookmarks: number[];
  waiting_seconds: number;
  problems: string[];
  /** Parity: the language Whisper is told; null when the model finds it */
  language?: string | null;
  /** The cloud service the sound goes to now; none when it stays on this computer */
  service?: string | null;
  /** Words still being spoken, shown lighter until their line comes (window only, AE5b) */
  preview?: { start: number; text: string } | null;
};

export type Recovered = { meeting_id: string; title: string; lines: number; audio_file: string | null; from_earlier_app: boolean; problem: string | null };

export type Access = 'granted' | 'denied' | 'not_asked' | 'unknown';

export type Overview = {
  live: Snapshot | null;
  microphones: { name: string; default: boolean }[];
  microphone: string | null;
  /** Parity: the outputs whose sound can be recorded, and the one chosen (null: the default) */
  outputs?: { name: string; default: boolean }[];
  output?: string | null;
  system_audio: boolean;
  /** "Transcript only: do not save audio", remembered */
  transcript_only: boolean;
  /** Words shown as they are spoken (AE5b) */
  live_preview?: boolean;
  /** The speech model stays loaded between recordings (PL3) */
  keep_model_ready?: boolean;
  permissions: {
    microphone: Access;
    system_audio: Access;
    microphone_settings: string | null;
    system_audio_settings: string | null;
    system_audio_supported: boolean;
  };
  model: string | null;
  model_problem: string | null;
  recovered: Recovered[];
  float_wanted: boolean;
};

export type Stopped = { meeting_id: string; folder: string; seconds: number; lines: number; audio_file: string | null; problem: string | null };

export type RecEvent =
  | { kind: 'state'; phase: Phase; seconds: number; meeting_id: string }
  | { kind: 'level'; peak: number; seconds: number }
  | { kind: 'line'; line: LiveLine }
  | { kind: 'preview'; start: number; text: string }
  | { kind: 'model'; state: string; message: string | null }
  | { kind: 'problem'; message: string }
  | { kind: 'service'; name: string | null }
  | { kind: 'saved'; meeting_id: string; audio_file: string | null; problem: string | null }
  | { kind: 'recovered'; meetings: Recovered[] }
  | { kind: 'quit_asked' };

export const overview = () => invoke<Overview>('recorder_overview');
/** Choices for one recording (plan AE5b) */
export type StartOptions = {
  language?: string | null;
  transcript_only?: boolean;
  kind?: 'thoughts' | null;
  /** Record more into this meeting, as a new part */
  continues?: string | null;
  /** AE6: the first recording of a meeting made with notes only */
  into?: string | null;
};

export const startRecording = (title?: string, options?: StartOptions) => invoke<Snapshot>('recording_start', { title: title ?? null, options: options ?? null });
export const setTranscriptOnly = (on: boolean) => invoke<void>('recording_set_transcript_only', { on });
export const setLivePreview = (on: boolean) => invoke<void>('recording_set_live_preview', { on });
export const setKeepModelReady = (on: boolean) => invoke<void>('recording_set_keep_model_ready', { on });
export const pauseRecording = () => invoke<void>('recording_pause');
export const resumeRecording = () => invoke<void>('recording_resume');
export const bookmark = () => invoke<number>('recording_bookmark');
export const stopRecording = () => invoke<Stopped>('recording_stop');
export const setMicrophone = (name: string | null) => invoke<string | null>('recording_set_microphone', { name });
export const setSystemAudio = (on: boolean) => invoke<void>('recording_set_system_audio', { on });
export const openPrivacySettings = (which: 'microphone' | 'system_audio') => invoke<void>('open_privacy_settings', { which });
export const showFloat = (show: boolean) => invoke<void>('recorder_float', { show });
export const showMainWindow = () => invoke<void>('show_main_window');
export const stopAndQuit = () => invoke<void>('recording_stop_and_quit');

export async function onRecording(handler: (event: RecEvent) => void): Promise<() => void> {
  return listen<RecEvent>('recording', (e) => handler(e.payload));
}

/** Under these a line is marked: the model was a little unsure of it, or very unsure */
export const UNSURE = 0.75;
export const VERY_UNSURE = 0.5;

/** What the dot beside a live line says, or null for no dot (sure enough, or the engine does not say) */
export function unsure(confidence: number | null | undefined): { level: 'some' | 'very'; words: string } | null {
  if (confidence == null || !(confidence >= 0) || confidence >= UNSURE) return null;
  return confidence < VERY_UNSURE ? { level: 'very', words: 'The model was very unsure of this line' } : { level: 'some', words: 'The model was a little unsure of this line' };
}

/** Folds one event into the live recording (null when none is going) */
export function apply(live: Snapshot | null, e: RecEvent): Snapshot | null {
  if (e.kind === 'recovered' || e.kind === 'quit_asked') return live;
  if (!live) return live;
  switch (e.kind) {
    case 'state':
      return { ...live, phase: e.phase, seconds: Math.max(live.seconds, e.seconds), preview: e.phase === 'recording' ? live.preview : null };
    case 'level':
      // Seconds only move forward, and only while recording. Twelve readings come each second and
      // the page shows whole seconds, so it is the same recording until the next one begins
      return live.phase === 'recording' && Math.floor(e.seconds) > Math.floor(live.seconds) ? { ...live, seconds: e.seconds } : live;
    case 'line': {
      if (live.lines.some((l) => l.id === e.line.id)) return live;
      // The final line takes the place of the preview of the same words
      const preview = live.preview && live.preview.start >= e.line.end - 0.05 ? live.preview : null;
      return { ...live, lines: [...live.lines, e.line], preview };
    }
    case 'preview':
      // A late preview of words whose line is already there is left out
      if (live.phase !== 'recording' || live.lines.some((l) => l.end > e.start + 0.05)) return live;
      return { ...live, preview: { start: e.start, text: e.text } };
    case 'model':
      return { ...live, model: e.state, model_message: e.message };
    case 'problem':
      return live.problems.includes(e.message) ? live : { ...live, problems: [...live.problems, e.message] };
    case 'service':
      return { ...live, service: e.name };
    case 'saved':
      return { ...live, phase: 'saved', preview: null, problems: e.problem ? [...live.problems, e.problem] : live.problems };
  }
}

/** "04:07" or "1:02:07" */
export function clock(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  const mm = Math.floor(s / 60) % 60;
  const ss = (s % 60).toString().padStart(2, '0');
  return s >= 3600 ? `${Math.floor(s / 3600)}:${mm.toString().padStart(2, '0')}:${ss}` : `${mm.toString().padStart(2, '0')}:${ss}`;
}

/** What the "getting ready" note says while the model loads, or null once it is ready */
export function readyNote(live: Snapshot): string | null {
  if (live.model === 'loading') return 'Getting the speech model ready. Everything you say is kept and written out in a moment.';
  if (live.model === 'failed') return live.model_message ?? 'The speech model could not be loaded. The audio is still being saved.';
  return null;
}

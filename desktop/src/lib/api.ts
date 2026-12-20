// The only way the UI reaches the app's core: Tauri commands.

import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { DownloadEvent, LibraryStatus, Listing, Meeting, ModelsView } from './types';

/** True inside the app's window; false in a plain browser */
export function inApp(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

const OUTSIDE = 'This page shows meetings only inside the Chatterleaf app.';

export async function libraryStatus(): Promise<LibraryStatus> {
  if (!inApp()) return { ready: false, problem: OUTSIDE };
  return invoke<LibraryStatus>('library_status');
}

export async function listMeetings(): Promise<Listing> {
  return invoke<Listing>('list_meetings');
}

export async function getMeeting(id: string): Promise<Meeting | null> {
  return invoke<Meeting | null>('get_meeting', { id });
}

// Speech models

export async function speechModels(): Promise<ModelsView> {
  return invoke<ModelsView>('speech_models');
}

export async function downloadModel(model: string): Promise<void> {
  return invoke('speech_download', { model });
}

export async function cancelDownload(model: string): Promise<void> {
  return invoke('speech_cancel_download', { model });
}

export async function deleteModel(model: string): Promise<ModelsView> {
  return invoke<ModelsView>('speech_delete_model', { model });
}

export async function selectModel(model: string): Promise<ModelsView> {
  return invoke<ModelsView>('speech_select_model', { model });
}

/** Calls `handler` with each download's progress; returns a function that stops listening */
export async function onDownload(handler: (event: DownloadEvent) => void): Promise<() => void> {
  return listen<DownloadEvent>('speech-download', (e) => handler(e.payload));
}

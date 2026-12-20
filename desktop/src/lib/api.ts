// The only way the UI reaches the app's core: Tauri commands.

import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { AiView, ChoiceForm, DownloadEvent, LibraryStatus, Listing, Meeting, ModelsView, SummaryEvent, TemplateInfo } from './types';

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

// Summaries and the AI choice

export async function summaryTemplates(): Promise<TemplateInfo[]> {
  return invoke<TemplateInfo[]>('summary_templates');
}

/** Starts writing a summary; it reports through `onSummary` */
export async function writeSummary(meetingId: string, templateId: string | null): Promise<void> {
  return invoke('summary_write', { meetingId, templateId });
}

/** Stops a summary being written; true when one was */
export async function cancelSummary(meetingId: string): Promise<boolean> {
  return invoke<boolean>('summary_cancel', { meetingId });
}

export async function onSummary(handler: (event: SummaryEvent) => void): Promise<() => void> {
  return listen<SummaryEvent>('summary', (e) => handler(e.payload));
}

export async function aiSettings(): Promise<AiView> {
  return invoke<AiView>('ai_settings');
}

export async function aiChoose(choice: ChoiceForm): Promise<AiView> {
  return invoke<AiView>('ai_choose', { choice });
}

/** Saves a key; an empty one removes it. Keys never come back to the window. */
export async function aiSetKey(provider: string, key: string): Promise<AiView> {
  return invoke<AiView>('ai_set_key', { provider, key });
}

export async function aiSetCloud(allow: boolean): Promise<AiView> {
  return invoke<AiView>('ai_set_cloud', { allow });
}

export async function aiModels(provider: string): Promise<string[]> {
  return invoke<string[]>('ai_models', { provider });
}

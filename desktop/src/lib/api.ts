// The only way the UI reaches the app's core: Tauri commands.

import { invoke } from '@tauri-apps/api/core';
import type { LibraryStatus, Listing, Meeting } from './types';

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

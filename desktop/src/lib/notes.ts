// My notes through the core (plan AE5b), and "Add to note" from an answer. An open notes editor
// for the meeting takes the answer itself (so nothing it has not saved yet is lost); with none
// open, the core adds it after the saved notes.

import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

export type Notes = { markdown: string; editable: boolean; reason: string | null };

export const getNotes = (meetingId: string) => invoke<Notes>('notes_get', { meetingId });
/** Saves the editor's text; `was` is what it started from, so lines added meanwhile are kept */
export const saveNotes = (meetingId: string, text: string, was: string | null) => invoke<Notes>('notes_save', { meetingId, text, was });
export const addAnswer = (meetingId: string, question: string, answer: string) => invoke<Notes>('notes_add_answer', { meetingId, question, answer });

/** Tells the core there is typing not saved yet, so a quit waits for it */
export const notesPending = (pending: boolean) => invoke<void>('notes_pending', { pending });
/** Tells the core the notes asked for are saved */
export const notesFlushed = () => invoke<void>('notes_flushed');
/** The core asks for the notes to be saved now (the app is quitting or the window closing) */
export const onNotesFlush = (handler: () => void): Promise<UnlistenFn> => listen('notes-flush', () => handler());

export const ADD_TO_NOTE = 'chatterleaf:add-to-note';
export type AddToNote = { meetingId: string; question: string; answer: string; done: Promise<void> | null };

/** Adds an answer to the meeting's notes, through its open editor when there is one */
export async function addToNote(meetingId: string, question: string, answer: string): Promise<void> {
  const detail: AddToNote = { meetingId, question, answer, done: null };
  const event = new CustomEvent<AddToNote>(ADD_TO_NOTE, { detail, cancelable: true });
  window.dispatchEvent(event);
  if (event.defaultPrevented && detail.done) return detail.done;
  await addAnswer(meetingId, question, answer);
}

/** How long typing rests before the notes are saved */
export const SAVE_AFTER_MS = 800;

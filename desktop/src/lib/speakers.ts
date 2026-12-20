// Speakers of a meeting and the people they are (plan AE5b): the commands in
// desktop/src-tauri/src/speakers.rs.

import { invoke } from '@tauri-apps/api/core';

export type Speaker = { key: string; person_id: string | null; name: string | null; lines: number; voice: boolean };

export type SoundsLike = {
  speaker_key: string;
  person_id: string;
  name: string;
  strength: 'likely' | 'possible';
  meetings: number;
  best: boolean;
};

export type PersonLine = { line_id: string; meeting_id: string; meeting_title: string; meeting_created_at: string | null; text: string; start: number };

export type PersonPage = { id: string; name: string; notes: string | null; is_me: boolean; elsewhere: boolean; voice: boolean; lines: PersonLine[] };

export type PersonFolder = { person_id: string; folder_id: string | null };

export const speakers = (meetingId: string) => invoke<Speaker[]>('speakers_list', { meetingId });
export const addSpeaker = (meetingId: string) => invoke<string>('speaker_add', { meetingId });
export const removeSpeaker = (meetingId: string, key: string) => invoke<void>('speaker_remove', { meetingId, key });
export const mergeSpeakers = (meetingId: string, from: string, into: string) => invoke<void>('speaker_merge', { meetingId, from, into });
/** The new speaker's key and how many lines moved */
export const splitSpeaker = (meetingId: string, lineId: string) => invoke<[string, number]>('speaker_split', { meetingId, lineId });
export const soundsLike = (meetingId: string) => invoke<SoundsLike[]>('speaker_suggestions', { meetingId });

export const mergePeople = (from: string, into: string) => invoke<void>('people_merge', { from, into });
export const setMe = (personId: string | null) => invoke<void>('person_set_me', { personId });
export const setPersonNotes = (personId: string, notes: string) => invoke<void>('person_notes', { personId, notes });
export const personPage = (personId: string) => invoke<PersonPage | null>('person_page', { personId });
export const forgetVoice = (personId: string) => invoke<number>('person_forget_voice', { personId });
export const peopleFolders = () => invoke<PersonFolder[]>('people_folders');

// The only way the UI reaches the app's core: Tauri commands.

import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { Found, Folder, FolderChange, ApplyPreview, Preferences, RetentionChoice, RetentionView, UpdateCheck, AskEvent, CheckEvent, LineChange, Person, PersonMeeting, AiView, ChoiceForm, DownloadEvent, LibraryStatus, Listing, Meeting, ModelsView, SummaryEvent, TemplateInfo, SpeechServiceView } from './types';
import type { LanguageView, ModelGuide, NameFormat, OllamaModel, Tried } from './types';
import type { AudioDone, MeetingDeleted, AudioView, LineCursor, LinePage, Made, Opened } from './types';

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
export async function writeSummary(meetingId: string, templateId: string | null, language: string | null = null): Promise<void> {
  return invoke('summary_write', { meetingId, templateId, language });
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

// Transcript changes, the check, Ask and people

/** Sets a line's words; returns its first text while it stays changed */
export async function editLine(meetingId: string, lineId: string, text: string, before: string | null): Promise<string | null> {
  return invoke<string | null>('transcript_edit_line', { meetingId, lineId, text, before });
}

/** Puts a changed line back; returns its first text */
export async function undoLine(meetingId: string, lineId: string): Promise<string> {
  return invoke<string>('transcript_undo_line', { meetingId, lineId });
}

/** One accepted fix at its own place in the line; returns the line's new text */
export async function fixLine(meetingId: string, lineId: string, find: string, replace: string, at: number | null): Promise<string> {
  return invoke<string>('transcript_fix', { meetingId, lineId, find, replace, at });
}

/** The same fix in the given lines; returns what changed, for undoing it at once */
export async function replaceInLines(meetingId: string, find: string, replace: string, lineIds: string[]): Promise<LineChange[]> {
  return invoke<LineChange[]>('transcript_replace_lines', { meetingId, find, replace, lineIds });
}

/** Undoes a batch from `replaceInLines`; returns the lines put back */
export async function restoreLines(meetingId: string, batch: LineChange[]): Promise<string[]> {
  return invoke<string[]>('transcript_restore_lines', { meetingId, batch });
}

/** Gives one line to another numbered speaker; returns that speaker's name */
export async function lineSpeaker(meetingId: string, lineId: string, speakerKey: string): Promise<string | null> {
  return invoke<string | null>('line_speaker', { meetingId, lineId, speakerKey });
}

/** Names a speaker (null clears it); returns the name as kept */
export async function nameSpeaker(meetingId: string, speakerKey: string, name: string | null): Promise<string | null> {
  return invoke<string | null>('speaker_name', { meetingId, speakerKey, name });
}

export async function listPeople(): Promise<Person[]> {
  return invoke<Person[]>('people_list');
}

export async function personMeetings(personId: string): Promise<PersonMeeting[]> {
  return invoke<PersonMeeting[]>('person_meetings', { personId });
}

export async function checkTranscript(meetingId: string): Promise<void> {
  return invoke('check_transcript', { meetingId });
}

export async function cancelCheck(meetingId: string): Promise<boolean> {
  return invoke<boolean>('check_cancel', { meetingId });
}

export async function onCheck(handler: (event: CheckEvent) => void): Promise<() => void> {
  return listen<CheckEvent>('check', (e) => handler(e.payload));
}

/** Asks about one meeting, or (no meeting) across the library; answers come through `onAsk` */
export async function ask(askId: string, question: string, meetingId: string | null): Promise<void> {
  return invoke('ask', { askId, question, meetingId });
}

export async function cancelAsk(askId: string): Promise<boolean> {
  return invoke<boolean>('ask_cancel', { askId });
}

export async function onAsk(handler: (event: AskEvent) => void): Promise<() => void> {
  return listen<AskEvent>('ask', (e) => handler(e.payload));
}

// Settings

export async function preferences(): Promise<Preferences> {
  return invoke<Preferences>('preferences');
}

export async function setReminder(on: boolean): Promise<void> {
  return invoke('set_reminder_on', { on });
}

export async function setAutoName(on: boolean): Promise<void> {
  return invoke('set_auto_name', { on });
}

// Parity, Folders: a folder's files while the Markdown export is on
export const markdownOn = () => invoke<boolean>('markdown_on');
export const showFolderFiles = (folderId: string) => invoke<void>('markdown_show_folder', { folderId });

/** Shows "recordings", "models" or "library" in Finder or Explorer */
export async function showFolder(which: 'recordings' | 'models' | 'library'): Promise<void> {
  return invoke('show_folder', { which });
}

/** Asks the release address for a newer version (only when the person presses the button) */
export async function checkForUpdate(): Promise<UpdateCheck> {
  return invoke<UpdateCheck>('check_for_update');
}

// ===== AE6: installing updates, and About's texts =====

/** Downloads the update the last check found, installs it and restarts; refused while recording */
export async function updateInstall(): Promise<void> {
  return invoke('update_install');
}

/** Why installing would be refused now (a recording, an import), or null */
export async function updateBlocked(): Promise<string | null> {
  return invoke<string | null>('update_blocked');
}

export type AboutTexts = { licence: string; notices: string };

/** The licence and the third-party notices */
export async function aboutTexts(): Promise<AboutTexts> {
  return invoke<AboutTexts>('about_texts');
}

export async function retentionView(): Promise<RetentionView> {
  return invoke<RetentionView>('retention_view');
}

export async function setRetention(setting: RetentionChoice): Promise<RetentionView> {
  return invoke<RetentionView>('retention_set', { setting });
}

export async function retentionPreview(setting: RetentionChoice, includeKept = false): Promise<ApplyPreview> {
  return invoke<ApplyPreview>('retention_preview', { setting, includeKept });
}

export async function retentionApply(setting: RetentionChoice, includeKept = false): Promise<RetentionView> {
  return invoke<RetentionView>('retention_apply', { setting, includeKept });
}

/** Yes to deleting the audio of the recordings held back */
export async function retentionConfirm(): Promise<RetentionView> {
  return invoke<RetentionView>('retention_confirm');
}

/** "Keep all recordings" to a batch held back: they keep their audio, the setting stays */
export async function retentionKeepHeld(): Promise<RetentionView> {
  return invoke<RetentionView>('retention_keep_held');
}

export async function retentionTrustClock(): Promise<RetentionView> {
  return invoke<RetentionView>('retention_trust_clock');
}

export async function onRetention(handler: () => void): Promise<() => void> {
  return listen('retention', () => handler());
}

// ===== Folders (AE5) =====

export const createFolder = (name: string) => invoke<Folder>('folder_create', { name });
export const renameFolder = (folderId: string, name: string) => invoke<Folder>('folder_rename', { folderId, name });
export const deleteFolder = (folderId: string) => invoke<FolderChange>('folder_delete', { folderId });
/** Files a meeting in a folder; null takes it out of every folder */
export const moveMeeting = (meetingId: string, folderId: string | null) => invoke<Folder | null>('meeting_move', { meetingId, folderId });

/** What went wrong, in the words the core gave */
export function problemText(e: unknown): string {
  return typeof e === 'string' ? e : e instanceof Error ? e.message : String(e);
}

/** Meetings whose title, transcript or typed notes hold the words, newest first */
export const searchMeetings = (query: string) => invoke<Found[]>('search_meetings', { query });

// ===== AE6: meetings made, renamed and deleted; the meeting page's audio, parts and pages =====

export const createMeeting = (title: string, folderId: string | null) => invoke<Made>('meeting_create', { title, folderId });
export const renameMeeting = (meetingId: string, title: string) => invoke<string>('meeting_rename', { meetingId, title });
/** Takes a new meeting away again if nothing was put in it; true when it went */
export const discardEmptyMeeting = (meetingId: string, title: string) => invoke<boolean>('meeting_discard_empty', { meetingId, title });
/** "gone", or "waiting" while a file is in use (the meeting is hidden and tried again later) */
export const deleteMeeting = (meetingId: string) => invoke<MeetingDeleted>('meeting_delete', { meetingId });
export const openMeeting = (meetingId: string, first?: number) => invoke<Opened | null>('meeting_open', { meetingId, first: first ?? null });
export const meetingLines = (meetingId: string, after: LineCursor, limit: number) => invoke<LinePage>('meeting_lines', { meetingId, after, limit });
export const meetingAudio = (meetingId: string) => invoke<AudioView | null>('meeting_audio', { meetingId });
export const keepAudio = (meetingId: string) => invoke<AudioView | null>('meeting_keep_audio', { meetingId });
export const deleteAudioNow = (meetingId: string) => invoke<AudioDone>('meeting_delete_audio', { meetingId });
export const showMeetingFolder = (meetingId: string) => invoke<void>('meeting_show_folder', { meetingId });
export const saveSummary = (meetingId: string, markdown: string) => invoke<string>('summary_save', { meetingId, markdown });

// ===== Parity: summaries and models =====

export const pasteSummary = (meetingId: string, markdown: string) => invoke<string>('summary_paste', { meetingId, markdown });
export const summaryLanguage = (meetingId: string) => invoke<LanguageView>('summary_language', { meetingId });
/** Keeps a meeting's summary language (null: as Settings has it); false when this window must */
export const setSummaryLanguage = (meetingId: string, language: string | null) => invoke<boolean>('summary_set_language', { meetingId, language });
export const downloadSummaryModel = (model: string) => invoke<void>('summary_model_download', { model });
export const cancelSummaryModel = (model: string) => invoke<void>('summary_model_cancel', { model });
export const deleteSummaryModel = (model: string) => invoke<AiView>('summary_model_delete', { model });
export const onSummaryModel = (handler: (event: DownloadEvent) => void) => listen<DownloadEvent>('summary-model-download', (e) => handler(e.payload));
export const ollamaModels = () => invoke<OllamaModel[]>('ollama_models');
export const pullOllama = (model: string) => invoke<void>('ollama_pull', { model });
export const cancelPullOllama = () => invoke<boolean>('ollama_pull_cancel');
export const deleteOllama = (model: string) => invoke<OllamaModel[]>('ollama_delete', { model });
export const onOllama = (handler: (event: DownloadEvent) => void) => listen<DownloadEvent>('ollama-download', (e) => handler(e.payload));
/** Asks the chosen model for one word */
export const testModel = () => invoke<Tried>('ai_test');
export const modelGuide = () => invoke<ModelGuide>('model_guide');
/** Times the chosen model on a made-up meeting; only for a model on this computer */
export const speedTest = () => invoke<Tried>('model_speed_test');
export const stopSpeedTest = () => invoke<boolean>('model_speed_stop');
export const openPricePage = (provider: string) => invoke<void>('price_page_open', { provider });
export const nameFormat = () => invoke<NameFormat>('name_format');
export const tryNameFormat = (format: string) => invoke<NameFormat>('name_format_try', { format });
export const setNameFormat = (format: string) => invoke<NameFormat>('name_format_set', { format });
export const suggestName = (meetingId: string) => invoke<string>('meeting_suggest_name', { meetingId });
/** Writes a summary (when `auto`) or a name for each recording saved since this was last asked */
export const afterRecordings = (auto: boolean, language: string | null) => invoke<string[]>('after_recordings', { auto, language });
export const onRecordingKept = (handler: () => void) => listen('recording-kept', () => handler());

// ===== Parity: speech engines and settings =====

/** The same fix in every line of the meeting; returns what changed, for undoing it at once */
export const replaceEverywhere = (meetingId: string, find: string, replace: string) => invoke<LineChange[]>('transcript_replace_everywhere', { meetingId, find, replace });

/** Opens a page from the core's own list ("recording-guide", "model:<id>", "price:<id>") in the browser */
export const openLink = (which: string) => invoke<void>('open_link', { which });

/** The cloud service someone already used before the switch, until they answer; null otherwise */
export const cloudNotice = () => invoke<string | null>('cloud_notice');
export const answerCloudNotice = (keepOn: boolean) => invoke<void>('cloud_notice_answer', { keepOn });

export const setNotifications = (on: boolean) => invoke<void>('set_notifications_on', { on });

/** Who transcribes live recordings: this computer (null) or "soniox"; never the key itself */
export const speechService = () => invoke<SpeechServiceView>('speech_service');
export const chooseSpeechService = (service: string | null) => invoke<SpeechServiceView>('speech_service_choose', { service });
/** Saves the Soniox key in the system's credential store; an empty one removes it */
export const setSpeechServiceKey = (key: string) => invoke<SpeechServiceView>('speech_service_key', { key });

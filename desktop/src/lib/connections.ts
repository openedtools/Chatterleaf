// The core's commands for Connections (AE5c): sync with the other devices, the Markdown export,
// and the Claude connector. Kept apart from api.ts so the two halves of AE5 merge cleanly.

import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

/** Counts from writing this computer's part of the library; never titles or paths */
export type SyncWrite = { written: number; unchanged: number; changed_in_vault: number; moved: number; deleted: number; failed: number; notes: number; people: number; folders: number; verified: boolean };
/** Counts from reading what other devices wrote */
export type SyncRead = { added: number; updated: number; removed: number; filed: number; waiting: number; skipped: number; folders_changed: boolean };

export type SyncStatus = {
  enabled: boolean;
  folder: string | null;
  last_run_at: string | null;
  last_report: SyncWrite | null;
  suggested_folder: string | null;
  /** The iPhone's or iPad's library in iCloud, while this Mac syncs with another folder */
  icloud_folder: string | null;
  last_read: SyncRead | null;
  last_error: string | null;
  /** The other devices, by their general names ("iPhone") */
  devices: string[];
  long_path: boolean;
  /** The earlier app's state cannot be told: offer "Sync anyway" */
  may_sync_anyway: boolean;
};

export type SyncPreview = { found: boolean; to_add: number; to_share: number; to_combine: number; leaves_current: boolean; downloading: boolean };
export type SyncRemoved = { removed: number; kept: number };

export const syncStatus = () => invoke<SyncStatus>('sync_status');
export const syncPreview = (folder: string) => invoke<SyncPreview>('sync_preview', { folder });
/** `startNew`: the person said yes to starting a new library in a folder that is not one */
export const syncTurnOn = (folder: string, startNew = false) => invoke<SyncStatus>('sync_turn_on', { folder, startNew });
export const syncTurnOff = () => invoke<SyncStatus>('sync_turn_off');
export const syncNow = () => invoke<SyncStatus>('sync_now');
/** The person says the earlier app is closed, when this app cannot tell */
export const syncAnyway = () => invoke<SyncStatus>('sync_anyway');
export const syncRemoveFiles = () => invoke<SyncRemoved>('sync_remove_files');
/** The device a meeting from elsewhere was recorded on ("iPhone"), or null for this computer's */
export const recordedOn = (meetingId: string) => invoke<string | null>('sync_recorded_on', { meetingId });
export const onSynced = (handler: () => void) => listen('vault-synced', handler);
/** The system's folder chooser; null when nothing was chosen */
export const chooseFolder = (title: string) => invoke<string | null>('choose_folder', { title });

export type MarkdownChanged = { meeting_id: string; title: string; path: string; state: 'edited' | 'missing' };
export type MarkdownStatus = { enabled: boolean; folder: string | null; last_export_at: string | null; exported: number; changed: MarkdownChanged[] };
export type MarkdownReport = { written: number; unchanged: number; changed_outside: number; removed: number; failed: number };

export const markdownStatus = () => invoke<MarkdownStatus>('markdown_status');
export const markdownTurnOn = (folder: string) => invoke<MarkdownReport>('markdown_turn_on', { folder });
export const markdownTurnOff = () => invoke<MarkdownStatus>('markdown_turn_off');
export const markdownExportAll = () => invoke<MarkdownReport>('markdown_export_all');
export const markdownReplace = (meetingId: string) => invoke<MarkdownStatus>('markdown_replace', { meetingId });

export type ConnectorStatus = {
  state: 'absent' | 'current' | 'stale' | 'partial' | 'unreadable';
  command: string;
  config: string;
  settings_file: string | null;
  unreadable_file: string | null;
  claude_desktop_found: boolean;
  development: boolean;
};
export type ConnectorTest = { ok: boolean; tools: number; meetings: number | null; message: string };

export const connectorStatus = () => invoke<ConnectorStatus>('connector_status');
export const connectorAdd = () => invoke<ConnectorStatus>('connector_add');
export const connectorRemove = () => invoke<ConnectorStatus>('connector_remove');
export const connectorTest = () => invoke<ConnectorTest>('connector_test');

const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

/** Chatterleaf's own folder in iCloud Drive, where the iPhone and iPad keep their library */
export const isAppFolder = (path: string) => /iCloud~com~openedtools~notes\/Documents\/?$/.test(path);

/** A folder's path as the person knows it: Finder never shows the names iCloud uses on disk */
export function folderName(path: string): string {
  if (isAppFolder(path)) return 'iCloud Drive, in Chatterleaf\u2019s own folder (the one your iPhone and iPad use)';
  const inDrive = path.split('/Library/Mobile Documents/com~apple~CloudDocs/')[1];
  return inDrive ? `iCloud Drive/${inDrive}` : path;
}

/** One plain line on how sync is doing */
export function syncLine(s: SyncStatus, now = Date.now()): string {
  if (!s.enabled) return 'Off. Your meetings stay on this computer.';
  if (s.last_error) return s.last_error;
  const r = s.last_report;
  if (!r || !s.last_run_at) return 'On. The first sync starts in a moment.';
  const ago = Math.max(0, Math.round((now - Date.parse(s.last_run_at)) / 60_000));
  const when = ago < 1 ? 'just now' : ago < 60 ? `${plural(ago, 'minute')} ago` : `at ${new Date(s.last_run_at).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}`;
  const parts = [`Synced ${when}.`];
  if (s.last_read && s.last_read.added + s.last_read.updated > 0) parts.push(`${plural(s.last_read.added + s.last_read.updated, 'meeting')} came in.`);
  if (s.last_read && s.last_read.waiting > 0) parts.push(`${plural(s.last_read.waiting, 'meeting')} waiting for the rest of its files.`);
  if (r.changed_in_vault > 0) parts.push(`${plural(r.changed_in_vault, 'file')} changed outside Chatterleaf ${r.changed_in_vault === 1 ? 'was' : 'were'} left alone.`);
  if (!r.verified) parts.push('Some files were busy; trying again in a minute.');
  return parts.join(' ');
}

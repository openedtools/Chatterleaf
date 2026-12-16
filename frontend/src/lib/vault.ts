/** What sync does with the files (spec F-SYNC-2): shown before anything is written. */
export const VAULT_DISCLOSURE =
  'Chatterleaf keeps your meetings, notes, people and folders in this folder as plain files, so your other devices can show them. ' +
  'If the folder is in iCloud Drive, Apple\'s iCloud software uploads the files, not this app. ' +
  'Without Advanced Data Protection turned on in your Apple account, Apple holds the keys to those files. ' +
  'Audio, voiceprints, API keys and settings are never written there.';

export interface VaultReport {
  written: number;
  unchanged: number;
  changed_in_vault: number;
  moved: number;
  deleted: number;
  failed: number;
  notes: number;
  people: number;
  folders: number;
  verified: boolean;
}

export interface VaultStatus {
  enabled: boolean;
  folder: string | null;
  last_export_at: string | null;
  last_report: VaultReport | null;
  suggested_folder: string | null;
  long_path: boolean;
  last_read?: VaultRead | null;
  last_error?: string | null;
  devices?: string[];
}

export interface VaultRead {
  added: number;
  updated: number;
  removed: number;
  waiting: number;
  skipped: number;
}

export interface VaultPreview {
  found: boolean;
  to_add: number;
  to_share: number;
  to_combine: number;
  leaves_current: boolean;
}

const count = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

/** What joining or starting a library does, in plain words, before anything is written (F-SYNC-11). */
export function describePreview(p: VaultPreview): string {
  const lines: string[] = [];
  if (p.leaves_current) lines.push('Your other devices read the folder you use now. They stop getting new meetings from this computer until they use this one too.');
  if (p.found && p.to_add) lines.push(`${count(p.to_add, 'meeting')} will be added to this computer.`);
  if (p.to_share) lines.push(`${count(p.to_share, 'meeting')} from this computer will be shared.`);
  if (p.to_combine) lines.push(p.to_combine === 1 ? '1 folder with the same name will be combined.' : `${p.to_combine} folders with the same name will be combined.`);
  if (p.found && !p.to_add && !p.to_share) lines.push('This computer already has everything in it.');
  return lines.join('\n');
}

/** The one line that says how sync is doing. */
export function syncLine(status: VaultStatus): string {
  const read = status.last_read;
  if (status.last_error) return `Not syncing: ${status.last_error}`;
  if (status.last_report && !status.last_report.verified) return 'Some files could not be saved yet. Chatterleaf tries again by itself.';
  if (read?.waiting) return `Waiting for ${count(read.waiting, 'meeting')} to arrive.`;
  if (!status.last_export_at) return 'Syncing for the first time.';
  return 'Up to date.';
}

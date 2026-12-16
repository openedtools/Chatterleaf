// The in-app updater (plan Phase U). Nothing here runs by itself: a check happens when the person
// presses "Check for updates", or at start-up once a day if they turned automatic checks on
// (off by default, spec NF-1). A check fetches one small file from this repository's latest
// release; nothing downloads before the person chooses to install.
import { check, type Update } from '@tauri-apps/plugin-updater';
import { relaunch } from '@tauri-apps/plugin-process';
import { invoke } from '@tauri-apps/api/core';
import { recordingBusy } from '@/lib/recordingBusy';

const AUTO_KEY = 'quire:auto-update-check';
const LAST_KEY = 'quire:last-update-check';
const DAY_MS = 24 * 60 * 60 * 1000;

export const readAutoCheck = (): boolean => {
  try { return localStorage.getItem(AUTO_KEY) === 'true'; } catch { return false; }
};
export const writeAutoCheck = (on: boolean): void => {
  try { localStorage.setItem(AUTO_KEY, on ? 'true' : 'false'); } catch { /* storage unavailable */ }
};

/** Automatic checks run at most once a day. */
export function dueForAutoCheck(lastCheckedMs: number | null, nowMs: number): boolean {
  return lastCheckedMs === null || !Number.isFinite(lastCheckedMs) || nowMs - lastCheckedMs >= DAY_MS || nowMs < lastCheckedMs;
}

export const lastChecked = (): number | null => {
  try {
    const v = localStorage.getItem(LAST_KEY);
    return v === null ? null : Number(v);
  } catch { return null; }
};
const markChecked = (): void => {
  try { localStorage.setItem(LAST_KEY, String(Date.now())); } catch { /* storage unavailable */ }
};

/** Asks the release for a newer version: null when this one is the latest. */
export async function checkForUpdate(): Promise<Update | null> {
  markChecked();
  return check();
}

export const RECORDING_BLOCKS_INSTALL = 'Finish the recording first. Installing restarts Chatterleaf.';

/** True while a recording starts, runs, or is still being stopped and saved (by Rust or by the
 *  page). A failed question counts as blocked: a restart must never cut a recording short. */
const installBlocked = async () => recordingBusy() || (await invoke<boolean>('update_install_blocked').catch(() => true));

/** Updates already downloaded, so a refused install does not download again. */
const downloaded = new WeakSet<object>();

/**
 * Downloads, installs and restarts. On Windows the installer takes over and ends the app.
 * A recording can start (from the tray) while the update downloads, so the recording check runs
 * again after the download; when it refuses, the download is kept for the next try.
 */
export async function installUpdate(update: Pick<Update, 'download' | 'install'>, blocked: () => Promise<boolean> = installBlocked): Promise<void> {
  if (await blocked()) throw new Error(RECORDING_BLOCKS_INSTALL);
  if (!downloaded.has(update)) {
    await update.download();
    downloaded.add(update);
  }
  if (await blocked()) throw new Error(RECORDING_BLOCKS_INSTALL);
  try {
    await update.install();
  } catch (error) {
    // The download may be used up; fetch it again next time
    downloaded.delete(update);
    throw error;
  }
  await relaunch();
}

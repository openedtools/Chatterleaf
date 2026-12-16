'use client';

import { useState } from 'react';
import type { Update } from '@tauri-apps/plugin-updater';
import { useRecordingState } from '@/contexts/RecordingStateContext';
import { recordingBusyStatus } from '@/lib/recordingBusy';
import { checkForUpdate, installUpdate, readAutoCheck, RECORDING_BLOCKS_INSTALL, writeAutoCheck } from '@/lib/updater';

type Status =
  | { kind: 'idle' }
  | { kind: 'checking' }
  | { kind: 'current' }
  | { kind: 'found'; update: Update; blocked?: boolean }
  | { kind: 'installing' }
  | { kind: 'error'; message: string };

/** Check for updates, in About (plan Phase U, UP1 and UP4). */
export function UpdateSection() {
  const { isRecording, status: recordingStatus } = useRecordingState();
  // From starting a recording until its meeting is saved; installing restarts Chatterleaf
  const recordingBusy = isRecording || recordingBusyStatus(recordingStatus);
  const [status, setStatus] = useState<Status>({ kind: 'idle' });
  const [auto, setAuto] = useState(readAutoCheck);

  const check = async () => {
    setStatus({ kind: 'checking' });
    try {
      const update = await checkForUpdate();
      setStatus(update ? { kind: 'found', update } : { kind: 'current' });
    } catch (error) {
      setStatus({ kind: 'error', message: `Could not check for updates: ${String(error)}` });
    }
  };

  const install = async (update: Update) => {
    setStatus({ kind: 'installing' });
    try {
      await installUpdate(update);
    } catch (error) {
      // A recording started while it downloaded: keep the offer, so it installs afterwards
      if (error instanceof Error && error.message === RECORDING_BLOCKS_INSTALL) {
        setStatus({ kind: 'found', update, blocked: true });
      } else {
        setStatus({ kind: 'error', message: `Could not install the update: ${String(error)}` });
      }
    }
  };

  const busy = status.kind === 'checking' || status.kind === 'installing';

  return (
    <section aria-labelledby="updates-heading" className="space-y-3 rounded-card border border-line bg-surface p-4">
      <h3 id="updates-heading" className="text-sm font-medium text-ink">Updates</h3>
      <div className="flex flex-wrap items-center gap-3">
        <button
          type="button"
          onClick={check}
          disabled={busy}
          className="inline-flex min-h-8 items-center rounded-full border border-line px-4 text-sm text-ink hover:bg-surface-hover disabled:opacity-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          {status.kind === 'checking' ? 'Checking…' : 'Check for updates'}
        </button>
        <p role="status" className="text-sm text-ink-muted">
          {status.kind === 'current' && 'You have the latest version.'}
          {status.kind === 'installing' && 'Downloading and installing. Chatterleaf will restart.'}
          {status.kind === 'error' && status.message}
        </p>
      </div>

      {status.kind === 'found' && (
        <div className="space-y-2" data-testid="update-found">
          <p className="text-sm text-ink">Version {status.update.version} is available.</p>
          {status.update.body && (
            <pre className="max-h-40 overflow-y-auto whitespace-pre-wrap font-sans text-xs leading-relaxed text-ink-muted">{status.update.body}</pre>
          )}
          {(recordingBusy || status.blocked) && <p className="text-sm text-ink-muted">{RECORDING_BLOCKS_INSTALL}</p>}
          <div className="flex gap-2">
            <button
              type="button"
              onClick={() => install(status.update)}
              disabled={recordingBusy}
              className="inline-flex min-h-8 items-center rounded-full bg-accent-strong px-4 text-sm text-on-accent disabled:opacity-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
            >
              Install and restart
            </button>
            <button
              type="button"
              onClick={() => setStatus({ kind: 'idle' })}
              className="inline-flex min-h-8 items-center rounded-full px-4 text-sm text-ink-muted hover:bg-surface-hover focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
            >
              Not now
            </button>
          </div>
        </div>
      )}

      <label className="flex items-start gap-2 text-sm text-ink">
        <input
          type="checkbox"
          checked={auto}
          onChange={(e) => { setAuto(e.target.checked); writeAutoCheck(e.target.checked); }}
          className="mt-0.5 h-4 w-4"
        />
        <span>
          Check for updates automatically
          <span className="block text-xs text-ink-muted">Off by default. Once a day at start-up, Chatterleaf asks this project&apos;s GitHub page for the newest version number. Nothing downloads until you choose.</span>
        </span>
      </label>
    </section>
  );
}

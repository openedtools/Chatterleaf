'use client';

import { useEffect } from 'react';
import { toast } from 'sonner';
import { invoke } from '@tauri-apps/api/core';
import { checkForUpdate, dueForAutoCheck, installUpdate, lastChecked, readAutoCheck } from '@/lib/updater';

/** The once-a-day check at start-up, only when the person turned it on (plan Phase U, UP1). */
export function AutoUpdateCheck({ ready }: { ready: boolean }) {
  useEffect(() => {
    if (!ready || !readAutoCheck() || !dueForAutoCheck(lastChecked(), Date.now())) return;
    checkForUpdate()
      .then((update) => {
        if (!update) return;
        toast.info(`Chatterleaf ${update.version} is available`, {
          id: 'update-available',
          duration: Infinity,
          action: {
            label: 'Install and restart',
            onClick: async () => {
              // read when pressed: this component sits outside the recording state
              if (await invoke<boolean>('is_recording').catch(() => false)) {
                toast.warning('Finish the recording first', { description: 'Installing restarts Chatterleaf.' });
                return;
              }
              installUpdate(update).catch((error) => toast.error('Could not install the update', { description: String(error) }));
            },
          },
        });
      })
      .catch(() => { /* a failed automatic check stays quiet; the button shows errors */ });
    // once per start-up
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ready]);
  return null;
}

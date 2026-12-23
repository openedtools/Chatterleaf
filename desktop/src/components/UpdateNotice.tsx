'use client';

// Updates (AE6): the "Install and restart" button, used in Settings, About, and the notice the
// daily check shows when it finds a newer version. The daily check runs only when the person
// turned it on (off by default), at most once a day, when the app starts.

import { useEffect, useState } from 'react';
import { checkForUpdate, updateBlocked, updateInstall } from '@/lib/api';
import { markChecked, shouldCheckAtStart } from '@/lib/updates';
import type { UpdateCheck } from '@/lib/types';

/** Downloads, installs and restarts; says why when it cannot (a recording, no connection) */
export function InstallButton({ version }: { version: string }) {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const install = async () => {
    setProblem(null);
    const blocked = await updateBlocked().catch(() => null);
    if (blocked) {
      setProblem(blocked);
      return;
    }
    setBusy(true);
    try {
      // The app restarts when this succeeds
      await updateInstall();
    } catch (e) {
      setProblem(String(e));
      setBusy(false);
    }
  };
  return (
    <>
      <button type="button" className="quiet-button" disabled={busy} onClick={() => void install()} aria-describedby={problem ? 'update-problem' : undefined}>
        {busy ? `Installing ${version}\u2026` : 'Install and restart'}
      </button>
      {problem && (
        <p className="settings-problem" id="update-problem" role="alert">
          {problem}
        </p>
      )}
    </>
  );
}

/** What is new, in a box that scrolls and can be reached by the keyboard */
export function ReleaseNotes({ answer }: { answer: UpdateCheck }) {
  if (!answer.available || !answer.notes) return null;
  return (
    <div className="release-notes" tabIndex={0} role="region" aria-label={`What is new in ${answer.available}`} data-testid="release-notes">
      {answer.notes}
    </div>
  );
}

/** At start, when the daily check is on and due: asks once, and shows what it found */
export function UpdateNotice() {
  const [found, setFound] = useState<UpdateCheck | null>(null);
  useEffect(() => {
    const now = Date.now();
    if (!shouldCheckAtStart(typeof localStorage === 'undefined' ? null : localStorage, now)) return;
    markChecked(now);
    checkForUpdate()
      .then((answer) => answer.available && setFound(answer))
      .catch(() => {
        // A daily check that fails stays quiet; the button in About says why
      });
  }, []);
  if (!found?.available) return null;
  return (
    <aside className="update-notice" role="status" aria-label="A newer version">
      <p>
        <strong>Chatterleaf {found.available} is out.</strong> Nothing is installed until you choose.
      </p>
      <ReleaseNotes answer={found} />
      <div className="update-notice-actions">
        <InstallButton version={found.available} />
        <button type="button" className="quiet-button" onClick={() => setFound(null)}>
          Not now
        </button>
      </div>
    </aside>
  );
}

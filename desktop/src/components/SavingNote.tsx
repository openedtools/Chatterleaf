'use client';

// Parity: for someone on another page while a recording is saved: that it is being saved, then the
// way to the meeting. The recording screen says this itself and opens the meeting.

import Link from 'next/link';
import { usePathname } from 'next/navigation';
import { useEffect, useState } from 'react';
import { useLibrary } from './Library';
import { useRecorder } from './Recorder';

export function SavingNote() {
  const { live, saved } = useRecorder();
  const { reload } = useLibrary();
  const path = usePathname();
  const here = path.startsWith('/record');
  /** The saving that has been answered: shown on the recording screen, opened or closed */
  const [seen, setSeen] = useState<typeof saved>(null);
  useEffect(() => {
    if (!saved) return;
    if (here) setSeen(saved);
    else void reload();
    // Only when a recording has just been saved
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [saved]);
  if (here) return null;
  if (live?.phase === 'saving') {
    return (
      <aside className="import-slip" aria-label="Saving the recording">
        <p role="status">Saving the recording: the last words are written out and the audio put together.</p>
      </aside>
    );
  }
  if (!saved || live || seen === saved) return null;
  return (
    <aside className="import-slip" aria-label="Recording saved">
      <p role="status">{saved.problem ? `Saved, with a problem: ${saved.problem}` : 'The recording is saved.'}</p>
      <div className="import-actions">
        <Link className="text-link" href={`/meeting/?id=${encodeURIComponent(saved.meeting_id)}`} onClick={() => setSeen(saved)}>
          View meeting
        </Link>
        <button type="button" className="quiet-button" onClick={() => setSeen(saved)}>
          Close
        </button>
      </div>
    </aside>
  );
}

'use client';

// Importing audio (plan AE5b): a quiet slip at the foot of the window while a file is read and
// transcribed, with Stop, and a link to the meeting once it is ready. A file dropped anywhere on
// the window is imported into the folder chosen in the sidebar.

import Link from 'next/link';
import { useCallback, useEffect, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { inApp, problemText } from '@/lib/api';
import { cancelImport, importFile, importing, importLine, importStatus, isAudioFile, onImport, type ImportEvent } from '@/lib/importing';
import { useLibrary } from './Library';
import { recordOptions } from './RecordChoices';

export const IMPORT_PROBLEM = 'chatterleaf:import-problem';

/** Starts an import, saying any refusal in the slip */
export async function startImport(path: string, folderId: string | null): Promise<void> {
  try {
    await importFile(path, folderId, await recordOptions(false));
  } catch (e) {
    window.dispatchEvent(new CustomEvent(IMPORT_PROBLEM, { detail: problemText(e) }));
  }
}

export function ImportProgress() {
  const { reload, folder } = useLibrary();
  const [event, setEvent] = useState<ImportEvent | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [over, setOver] = useState(false);
  const shownDone = useRef<string | null>(null);

  const take = useCallback(
    (e: ImportEvent) => {
      setProblem(null);
      setEvent(e);
      if (e.state === 'done' && shownDone.current !== e.job) {
        shownDone.current = e.job;
        void reload();
      }
    },
    [reload],
  );

  useEffect(() => {
    if (!inApp()) return;
    let gone = false;
    const stops: Promise<() => void>[] = [onImport((e) => !gone && take(e))];
    importStatus()
      .then((e) => !gone && e && importing(e) && setEvent(e))
      .catch(() => {});
    const said = (e: Event) => setProblem((e as CustomEvent<string>).detail);
    window.addEventListener(IMPORT_PROBLEM, said);
    return () => {
      gone = true;
      window.removeEventListener(IMPORT_PROBLEM, said);
      for (const s of stops) void s.then((f) => f());
    };
  }, [take]);

  // A file dropped on the window
  const folderNow = useRef(folder);
  folderNow.current = folder;
  useEffect(() => {
    if (!inApp()) return;
    const stops = [
      listen<{ paths?: string[] }>('tauri://drag-enter', (e) => setOver((e.payload.paths ?? []).some(isAudioFile))),
      listen('tauri://drag-leave', () => setOver(false)),
      listen<{ paths?: string[] }>('tauri://drag-drop', (e) => {
        setOver(false);
        const paths = e.payload.paths ?? [];
        const audio = paths.find(isAudioFile);
        if (audio) void startImport(audio, folderNow.current);
        else if (paths.length) setProblem('Only audio files can be imported: MP4, M4A, WAV, MP3, FLAC, OGG, AAC, MKV, WebM or WMA.');
      }),
    ];
    return () => {
      for (const s of stops) void s.then((f) => f());
    };
  }, []);

  const close = () => {
    setEvent(null);
    setProblem(null);
  };

  return (
    <>
      {over && (
        <div className="import-drop" aria-hidden="true">
          <p>Drop to import this recording</p>
        </div>
      )}
      {(event || problem) && (
        <aside className="import-slip" aria-label="Import" aria-live="polite">
          <p role="status">{problem ?? (event && importLine(event))}</p>
          {!problem && event?.state === 'transcribing' && (
            <div className="import-bar" aria-hidden="true">
              <span style={{ width: `${Math.round(event.done * 100)}%` }} />
            </div>
          )}
          <div className="import-actions">
            {!problem && importing(event) ? (
              <button type="button" className="quiet-button" onClick={() => void cancelImport()}>
                Stop
              </button>
            ) : (
              <>
                {!problem && event?.state === 'done' && (
                  <Link className="text-link" href={`/meeting/?id=${encodeURIComponent(event.meeting_id)}`} onClick={close}>
                    Open it
                  </Link>
                )}
                <button type="button" className="quiet-button" onClick={close}>
                  Close
                </button>
              </>
            )}
          </div>
        </aside>
      )}
    </>
  );
}

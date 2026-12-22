'use client';

// Importing audio (plan AE5b): a quiet slip at the foot of the window while a file is read and
// transcribed, with Stop, and a link to the meeting once it is ready. Files dropped anywhere on
// the window are imported one after another into the folder chosen in the sidebar. Quitting
// during an import asks first here.

import Link from 'next/link';
import { useCallback, useEffect, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { inApp, problemText } from '@/lib/api';
import { cancelImport, ended, importFile, importing, importLine, importStatus, isAudioFile, onImport, stopImportAndQuit, type ImportEvent } from '@/lib/importing';
import { looksLikePicture, pictureTaker } from '@/lib/parity-recording';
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

/** True while a file is being imported (recording waits for it) */
export function useImportRunning(): boolean {
  const [running, setRunning] = useState(false);
  useEffect(() => {
    if (!inApp()) return;
    let gone = false;
    const stop = onImport((e) => {
      if (gone || e.state === 'quit_asked') return;
      setRunning(importing(e));
    });
    importStatus()
      .then((e) => !gone && setRunning(importing(e)))
      .catch(() => {});
    return () => {
      gone = true;
      void stop.then((f) => f());
    };
  }, []);
  return running;
}

export function ImportProgress() {
  const { reload, folder } = useLibrary();
  const [event, setEvent] = useState<ImportEvent | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [over, setOver] = useState<'audio' | 'picture' | null>(null);
  const [stopping, setStopping] = useState(false);
  const [quitAsked, setQuitAsked] = useState(false);
  const shownDone = useRef<string | null>(null);
  // Files dropped together wait here, imported one after another
  const waiting = useRef<string[]>([]);
  const [count, setCount] = useState<{ at: number; of: number } | null>(null);
  const folderNow = useRef(folder);
  folderNow.current = folder;

  const next = useCallback(() => {
    const path = waiting.current.shift();
    if (!path) {
      setCount(null);
      return;
    }
    setCount((c) => (c ? { at: c.at + 1, of: c.of } : c));
    void startImport(path, folderNow.current);
  }, []);

  const take = useCallback(
    (e: ImportEvent) => {
      if (e.state === 'quit_asked') {
        setQuitAsked(true);
        return;
      }
      setProblem(null);
      setEvent(e);
      if (!ended(e)) return;
      setStopping(false);
      setQuitAsked(false);
      if (e.state === 'done' && shownDone.current !== e.job) {
        shownDone.current = e.job;
        void reload();
      }
      // A stop stops the rest too
      if (e.state === 'cancelled') {
        waiting.current = [];
        setCount(null);
      } else if (waiting.current.length) next();
      else setCount(null);
    },
    [reload, next],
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

  // Files dropped on the window
  useEffect(() => {
    if (!inApp()) return;
    const stops = [
      listen<{ paths?: string[] }>('tauri://drag-enter', (e) => {
        const paths = e.payload.paths ?? [];
        // Parity: a picture goes into the notes, when they are open
        setOver(paths.some(isAudioFile) ? 'audio' : pictureTaker() && paths.some(looksLikePicture) ? 'picture' : null);
      }),
      listen('tauri://drag-leave', () => setOver(null)),
      listen<{ paths?: string[] }>('tauri://drag-drop', (e) => {
        setOver(null);
        const paths = e.payload.paths ?? [];
        const audio = paths.filter(isAudioFile);
        const pictures = paths.filter(looksLikePicture);
        const taker = pictureTaker();
        if (pictures.length && taker) {
          taker(pictures);
          if (!audio.length) return;
        }
        if (!audio.length) {
          if (paths.length) setProblem('Only audio files can be imported: MP4, M4A, WAV, MP3, FLAC, OGG, AAC, MKV, WebM or WMA.');
          return;
        }
        waiting.current.push(...audio);
        setCount((c) => (c ? { at: c.at, of: c.of + audio.length } : audio.length > 1 ? { at: 0, of: audio.length } : null));
        // Started now unless one is going; the rest follow as each ends
        void importStatus()
          .then((s) => (importing(s) ? undefined : next()))
          .catch(() => next());
      }),
    ];
    return () => {
      for (const s of stops) void s.then((f) => f());
    };
  }, [next]);

  const stop = () => {
    setStopping(true);
    void cancelImport();
  };

  const close = () => {
    setEvent(null);
    setProblem(null);
  };

  return (
    <>
      {over && (
        <div className="import-drop" aria-hidden="true">
          <p>{over === 'audio' ? 'Drop to import this recording' : 'Drop to add it to your notes'}</p>
        </div>
      )}
      {quitAsked && (
        <div className="import-slip" role="alertdialog" aria-label="Quit during an import">
          <p>{importLine({ state: 'quit_asked' })}</p>
          <div className="import-actions">
            <button type="button" className="quiet-button" onClick={() => void stopImportAndQuit()}>
              Stop and quit
            </button>
            <button type="button" className="quiet-button" onClick={() => setQuitAsked(false)}>
              Keep importing
            </button>
          </div>
        </div>
      )}
      {!quitAsked && (event || problem) && (
        <aside className="import-slip" aria-label="Import" aria-live="polite">
          <p role="status">
            {problem ?? (stopping && importing(event) ? 'Stopping\u2026' : event && importLine(event))}
            {!problem && count && count.of > 1 && importing(event) ? ` (${count.at} of ${count.of})` : ''}
          </p>
          {!problem && event?.state === 'transcribing' && (
            <div className="import-bar" aria-hidden="true">
              <span style={{ width: `${Math.round(event.done * 100)}%` }} />
            </div>
          )}
          <div className="import-actions">
            {!problem && importing(event) ? (
              <button type="button" className="quiet-button" onClick={stop} disabled={stopping}>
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

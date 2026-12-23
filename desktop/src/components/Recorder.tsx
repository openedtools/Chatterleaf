'use client';

// The recording as every page of a window sees it: the live recording (from the core's
// `recording` event), the microphones and permissions, recordings recovered at start, and the
// actions. The voice line reads the levels through `onLevel`, so twelve readings a second redraw
// only the line, not the page.

import { createContext, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from 'react';
import { inApp, moveMeeting, onDownload } from '@/lib/api';
import { useKeepFocus } from '@/lib/keepFocus';
import * as rec from '@/lib/recording';

type Recorder = {
  info: rec.Overview | null;
  live: rec.Snapshot | null;
  /** The meeting just saved, until the page moves on */
  saved: rec.Stopped | null;
  /** Why the last action failed, in words for the person */
  problem: string | null;
  busy: boolean;
  /** Starts a recording, filed in `folder` when one is given */
  start: (folder?: string | null, options?: rec.StartOptions) => Promise<boolean>;
  /** The options of the recording started from this window (for the consent reminder) */
  started: rec.StartOptions | null;
  setTranscriptOnly: (on: boolean) => Promise<void>;
  pause: () => Promise<void>;
  resume: () => Promise<void>;
  stop: () => Promise<rec.Stopped | null>;
  /** Marks this moment; returns its time, or null when it could not */
  bookmark: () => Promise<number | null>;
  chooseMicrophone: (name: string | null) => Promise<void>;
  setSystemAudio: (on: boolean) => Promise<void>;
  setFloat: (show: boolean) => Promise<void>;
  refresh: () => Promise<void>;
  /** Calls `fn` with each level reading; returns a function that stops */
  onLevel: (fn: (peak: number) => void) => () => void;
  /** The person tried to quit while recording: the window asks what to do */
  quitAsked: boolean;
  answerQuit: (stop: boolean) => Promise<void>;
};

const Context = createContext<Recorder | null>(null);

function words(e: unknown): string {
  return typeof e === 'string' ? e : e instanceof Error ? e.message : String(e);
}

export function RecorderProvider({ children }: { children: ReactNode }) {
  const [info, setInfo] = useState<rec.Overview | null>(null);
  const [live, setLive] = useState<rec.Snapshot | null>(null);
  const [saved, setSaved] = useState<rec.Stopped | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [quitAsked, setQuitAsked] = useState(false);
  const [started, setStarted] = useState<rec.StartOptions | null>(null);
  const levels = useRef(new Set<(peak: number) => void>());
  const liveId = useRef<string | null>(null);
  useEffect(() => {
    liveId.current = live?.meeting_id ?? null;
  }, [live]);

  const refresh = useCallback(async () => {
    if (!inApp()) return;
    try {
      const o = await rec.overview();
      setInfo(o);
      setLive(o.live);
    } catch (e) {
      setProblem(words(e));
    }
  }, []);

  useEffect(() => {
    if (!inApp()) return;
    let stop: (() => void) | null = null;
    let gone = false;
    rec
      .onRecording((e) => {
        if (e.kind === 'level') levels.current.forEach((fn) => fn(e.peak));
        if (e.kind === 'quit_asked') setQuitAsked(true);
        if (e.kind === 'recovered') setInfo((i) => (i ? { ...i, recovered: e.meetings } : i));
        // Another window started the recording: fetch it whole
        if (e.kind === 'state' && e.phase === 'recording' && liveId.current !== e.meeting_id) {
          // Parity: the one saved before is over with, or this one's saving would show that meeting
          setSaved(null);
          void refresh();
        }
        // Saved, from whichever window pressed Stop
        if (e.kind === 'saved') {
          setSaved((s) => s ?? { meeting_id: e.meeting_id, folder: '', seconds: 0, lines: 0, audio_file: e.audio_file, problem: e.problem });
          setLive(null);
          return;
        }
        setLive((l) => rec.apply(l, e));
      })
      .then((un) => {
        if (gone) un();
        else stop = un;
      });
    void refresh();
    return () => {
      gone = true;
      stop?.();
    };
  }, [refresh]);

  // A speech model that has just arrived (or gone wrong) changes whether recording can transcribe
  useEffect(() => {
    if (!inApp()) return;
    let stop: (() => void) | null = null;
    let gone = false;
    void onDownload((e) => {
      if (e.state !== 'downloading') void refresh();
    }).then((un) => {
      if (gone) un();
      else stop = un;
    });
    return () => {
      gone = true;
      stop?.();
    };
  }, [refresh]);

  const act = useCallback(async <T,>(fn: () => Promise<T>): Promise<T | null> => {
    setBusy(true);
    setProblem(null);
    try {
      return await fn();
    } catch (e) {
      setProblem(words(e));
      return null;
    } finally {
      setBusy(false);
    }
  }, []);

  /** The same for work with nothing to give back: whether it was done, so the page never shows a
   * choice that was not kept */
  const done = async (fn: () => Promise<unknown>) => (await act(async () => (await fn(), true))) === true;

  // Stable, so the voice line keeps one gate (and its learnt room noise) for the whole recording
  const onLevel = useCallback((fn: (peak: number) => void) => {
    levels.current.add(fn);
    return () => {
      levels.current.delete(fn);
    };
  }, []);

  const value: Recorder = {
    info,
    live,
    saved,
    problem,
    busy,
    refresh,
    started,
    setTranscriptOnly: async (on) => {
      if (await done(() => rec.setTranscriptOnly(on))) setInfo((i) => (i ? { ...i, transcript_only: on } : i));
    },
    start: async (folder?: string | null, options?: rec.StartOptions) => {
      setSaved(null);
      setStarted(options ?? {});
      const s = await act(() => rec.startRecording(undefined, options));
      if (s) setLive(s);
      // Filed once it exists; the recording goes on if filing fails, and says so
      if (s && folder)
        await moveMeeting(s.meeting_id, folder).catch((e) => setProblem(`The recording goes on, but it could not be put in its folder: ${words(e)}`));
      return Boolean(s);
    },
    pause: async () => {
      await act(rec.pauseRecording);
    },
    resume: async () => {
      await act(rec.resumeRecording);
    },
    stop: async () => {
      setLive((l) => (l ? { ...l, phase: 'saving' } : l));
      const s = await act(rec.stopRecording);
      if (s) setSaved(s);
      setLive(null);
      return s;
    },
    bookmark: async () => {
      const at = await act(rec.bookmark);
      if (at !== null) setLive((l) => (l ? { ...l, bookmarks: [...l.bookmarks, at] } : l));
      return at;
    },
    chooseMicrophone: async (name) => {
      let opened: string | null = null;
      const chosen = await done(async () => {
        opened = await rec.setMicrophone(name);
      });
      if (chosen) setInfo((i) => (i ? { ...i, microphone: name } : i));
      if (opened !== null) setLive((l) => (l ? { ...l, microphone: opened } : l));
    },
    setSystemAudio: async (on) => {
      if (await done(() => rec.setSystemAudio(on))) setInfo((i) => (i ? { ...i, system_audio: on } : i));
    },
    setFloat: async (show) => {
      if (await done(() => rec.showFloat(show))) setInfo((i) => (i ? { ...i, float_wanted: show } : i));
    },
    onLevel,
    quitAsked,
    answerQuit: async (stop) => {
      if (!stop) {
        setQuitAsked(false);
        return;
      }
      setLive((l) => (l ? { ...l, phase: 'saving' } : l));
      // Saves everything (the last words transcribed, the audio joined), then the app quits
      await act(rec.stopAndQuit);
      setQuitAsked(false);
    },
  };
  return <Context.Provider value={value}>{children}</Context.Provider>;
}

export function useRecorder(): Recorder {
  const r = useContext(Context);
  if (!r) throw new Error('useRecorder outside RecorderProvider');
  return r;
}

/** Asked when the person quits while recording: stop and save first, or keep recording */
export function QuitQuestion() {
  const { quitAsked, answerQuit, busy, live } = useRecorder();
  const box = useRef<HTMLDivElement>(null);
  useKeepFocus(box, quitAsked);
  if (!quitAsked) return null;
  const saving = live?.phase === 'saving';
  return (
    <div className="quit-backdrop">
      <div ref={box} tabIndex={-1} className="quit-question" role="alertdialog" aria-modal="true" aria-labelledby="quit-title" aria-describedby="quit-text">
        <h2 id="quit-title">A recording is going</h2>
        <p id="quit-text">
          {saving
            ? 'Saving the recording: the last words are being written out and the audio put together. Chatterleaf quits when it is done.'
            : 'Quitting now would stop it. Stop and save it first, or keep recording?'}
        </p>
        <div className="quit-buttons">
          <button type="button" className="quit-keep" onClick={() => void answerQuit(false)} disabled={busy || saving} autoFocus>
            Keep recording
          </button>
          <button type="button" className="quit-stop" onClick={() => void answerQuit(true)} disabled={busy || saving}>
            Stop, save and quit
          </button>
        </div>
      </div>
    </div>
  );
}

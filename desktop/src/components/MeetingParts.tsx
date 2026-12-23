'use client';

// The saved meeting page's own pieces (plan AE6): the line between notes and transcript, moved
// by dragging or with the arrow keys and kept on this computer; the audio's state in words with
// Keep this one and Delete audio now; a meeting with notes and no recording yet, recorded into
// from here; and a summary changed by hand.

import { useRouter } from 'next/navigation';
import { useEffect, useRef, useState } from 'react';
import { deleteAudioNow, keepAudio, problemText, saveSummary } from '@/lib/api';
import { AUDIO_DELETED, audioWords, clamp, forKey, keep, markStartingInto, readKept, SPLIT } from '@/lib/meetings';
import type { AudioView } from '@/lib/types';
import { Menu } from './Menu';
import { recordOptions } from './RecordChoices';
import { useRecorder } from './Recorder';
import { say } from './Handoff';
import { WaveIcon } from './Icons';

/** The transcript's share of the columns, in percent, kept on this computer */
export function useSplit() {
  const [share, setShare] = useState(SPLIT.start);
  useEffect(() => setShare(readKept(SPLIT)), []);
  const set = (n: number, save = true) => {
    const v = clamp(SPLIT, n);
    setShare(v);
    if (save) keep(SPLIT, v);
  };
  return { share, set };
}

/** The line between notes and transcript */
export function SplitBar({ share, onMove, columns }: { share: number; onMove: (n: number, save?: boolean) => void; columns: React.RefObject<HTMLDivElement | null> }) {
  const moved = useRef<number | null>(null);
  const at = (x: number) => {
    const box = columns.current?.getBoundingClientRect();
    if (!box || box.width <= 0) return share;
    // The transcript is on the right: its share is what lies right of the pointer
    return ((box.right - x) / box.width) * 100;
  };
  return (
    <div
      className="split-bar"
      role="separator"
      aria-orientation="vertical"
      aria-label="Resize transcript and notes"
      aria-valuemin={SPLIT.least}
      aria-valuemax={SPLIT.most}
      aria-valuenow={share}
      aria-valuetext={`Transcript ${share} percent`}
      title="Drag to resize. Double-click to reset."
      tabIndex={0}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        e.preventDefault();
        moved.current = null;
        e.currentTarget.setPointerCapture(e.pointerId);
      }}
      onPointerMove={(e) => {
        if (!e.currentTarget.hasPointerCapture(e.pointerId)) return;
        moved.current = clamp(SPLIT, at(e.clientX));
        onMove(moved.current, false);
      }}
      onPointerUp={(e) => {
        e.currentTarget.releasePointerCapture(e.pointerId);
        if (moved.current != null) onMove(moved.current);
      }}
      onKeyDown={(e) => {
        // Left gives the transcript more room (the line moves left), as it looks
        const flipped = e.key === 'ArrowLeft' ? 'ArrowRight' : e.key === 'ArrowRight' ? 'ArrowLeft' : e.key;
        const next = forKey(SPLIT, share, flipped);
        if (next == null) return;
        e.preventDefault();
        onMove(next);
      }}
      onDoubleClick={() => onMove(SPLIT.start)}
    />
  );
}

/** "Audio kept until 8 Jan" and the like, with Keep this one and Delete audio now */
export function AudioStatus({ meetingId, audio, onAudio }: { meetingId: string; audio: AudioView | null; onAudio: (a: AudioView | null) => void }) {
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const holder = useRef<HTMLSpanElement>(null);
  // The keyboard goes back to the audio words (or the line of facts once they are plain words)
  const back = () =>
    requestAnimationFrame(() => (holder.current?.querySelector<HTMLElement>('button') ?? document.querySelector<HTMLElement>('.meeting-head h1'))?.focus());
  const words = audioWords(audio);
  if (!words || !audio) return null;
  const choices = audio.state === 'present' && !audio.elsewhere;
  const keepIt = async () => {
    setProblem(null);
    try {
      onAudio(await keepAudio(meetingId));
      say('This recording is kept. Its audio stays until you delete it.');
      back();
    } catch (e) {
      setProblem(problemText(e));
    }
  };
  const remove = async () => {
    setBusy(true);
    setProblem(null);
    try {
      const done = await deleteAudioNow(meetingId);
      if (done.audio) onAudio(done.audio);
      say(AUDIO_DELETED[done.result] ?? 'Done.');
      setAsking(false);
      back();
    } catch (e) {
      setProblem(problemText(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <>
      <span className="audio-status" ref={holder}>
        <WaveIcon />
        {choices ? (
          <Menu
            label="Audio options"
            className="quiet-button folder-chip"
            button={<span>{words}</span>}
            items={[
              ...(audio.retention === 'keep' ? [] : [{ key: 'keep', label: 'Keep this one', onChoose: () => void keepIt() }]),
              { key: 'delete', label: 'Delete audio now', onChoose: () => setAsking(true) },
            ]}
          />
        ) : (
          <span>{words}</span>
        )}
      </span>
      {(asking || problem) && (
        <div
          className="audio-ask"
          role="group"
          aria-label={"Delete this recording\u2019s audio?"}
          onKeyDown={(e) => {
            if (e.key === 'Escape') {
              e.preventDefault();
              setAsking(false);
              setProblem(null);
              back();
            }
          }}
        >
          {asking && (
            <>
              <p>
                <strong>Delete this recording&rsquo;s audio?</strong> The audio file goes to the Bin. The transcript, notes and summary stay. Speakers can no longer be found again for this meeting.
              </p>
              <div className="buttons">
                <button type="button" className="settings-button" disabled={busy} onClick={() => void remove()}>
                  Delete audio
                </button>
                <button
                  type="button"
                  className="quiet-button"
                  autoFocus
                  onClick={() => {
                    setAsking(false);
                    back();
                  }}
                >
                  Keep it
                </button>
              </div>
            </>
          )}
          {problem && (
            <p className="side-problem" role="alert">
              {problem}
            </p>
          )}
        </div>
      )}
    </>
  );
}

/** A meeting with notes and no recording yet: Record records into it */
export function NoRecording({ meetingId, elsewhere }: { meetingId: string; elsewhere: boolean }) {
  const r = useRecorder();
  const router = useRouter();
  const [asked, setAsked] = useState(false);
  useEffect(() => {
    if (asked && r.problem) {
      say(r.problem);
      setAsked(false);
    }
  }, [asked, r.problem]);
  const going = !!r.live && r.live.phase !== 'saved';
  if (elsewhere)
    return (
      <section className="no-recording" aria-label="No recording yet">
        <h3>No recording yet</h3>
        <p>This meeting has notes and no recording.</p>
      </section>
    );
  return (
    <section className="no-recording" aria-label="No recording yet">
      <h3>No recording yet</h3>
      <p>Take notes now. Record when the meeting starts and the transcript joins this meeting.</p>
      <button
        type="button"
        className="record-into"
        disabled={going || r.busy}
        aria-describedby={going ? 'no-recording-why' : undefined}
        onClick={() => {
          setAsked(true);
          markStartingInto(meetingId, true);
          void recordOptions(r.info?.transcript_only ?? false)
            .then(({ language, transcript_only }) => r.start(null, { language, transcript_only, into: meetingId }))
            .finally(() => markStartingInto(meetingId, false))
            .then((started) => {
              if (started) {
                setAsked(false);
                router.push('/record/');
              }
            });
        }}
      >
        Record
      </button>
      {going && (
        <p className="why" id="no-recording-why">
          Another recording is in progress.
        </p>
      )}
    </section>
  );
}

// Summaries being changed by hand, by meeting: leaving the meeting and coming back finds the words
// again, as long as the summary underneath is still the same
const drafts = new Map<string, { text: string; draft: string }>();

export function summaryDraft(meetingId: string, text: string | null): string | null {
  const kept = drafts.get(meetingId);
  return kept && kept.text === text ? kept.draft : null;
}

/** The summary as Markdown, changed by hand and saved */
export function SummaryEdit({ meetingId, text, onSaved, onCancel }: { meetingId: string; text: string; onSaved: (markdown: string) => void; onCancel: () => void }) {
  const [draft, setDraft] = useState(() => summaryDraft(meetingId, text) ?? text);
  const [busy, setBusy] = useState(false);
  const [asking, setAsking] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const area = useRef<HTMLTextAreaElement>(null);
  const change = (words: string) => {
    setDraft(words);
    if (words === text) drafts.delete(meetingId);
    else drafts.set(meetingId, { text, draft: words });
  };
  const leave = () => {
    drafts.delete(meetingId);
    onCancel();
  };
  // Changed words are never thrown away by one key or click
  const cancel = () => (draft === text ? leave() : setAsking(true));
  return (
    <form
      className="summary-edit"
      aria-label="Edit summary"
      onSubmit={(e) => {
        e.preventDefault();
        setBusy(true);
        setProblem(null);
        saveSummary(meetingId, draft)
          .then((saved) => {
            drafts.delete(meetingId);
            onSaved(saved);
          })
          .catch((err) => setProblem(problemText(err)))
          .finally(() => setBusy(false));
      }}
    >
      <textarea ref={area} aria-label="Summary text" value={draft} autoFocus spellCheck onChange={(e) => change(e.target.value)} onKeyDown={(e) => e.key === 'Escape' && cancel()} />
      {asking && draft !== text ? (
        <p className="speaker-remove" role="group" aria-label="Leave without your changes">
          Your changes to this summary are not saved.{' '}
          <button type="button" className="quiet-button" onClick={leave}>
            Discard changes
          </button>
          <button
            type="button"
            className="quiet-button"
            autoFocus
            onClick={() => {
              setAsking(false);
              area.current?.focus();
            }}
          >
            Keep editing
          </button>
        </p>
      ) : null}
      <div className="buttons">
        <button type="submit" className="paper-button" disabled={busy || !draft.trim()}>
          Save summary
        </button>
        <button type="button" className="quiet-button" onClick={cancel}>
          Cancel
        </button>
      </div>
      {problem && (
        <p className="summary-problem" role="alert">
          {problem}
        </p>
      )}
    </form>
  );
}

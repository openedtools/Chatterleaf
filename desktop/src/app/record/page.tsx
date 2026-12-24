'use client';

// The recording screen in the paper look: the leaf line, "Recording" and the time, paper buttons
// for Pause, Bookmark and Stop, the microphone with a way to change it, the live transcript with
// the newest lines on paper notes, and the vine of recorded time. Stop saves and opens the meeting.

import { Divider } from '@/components/Divider';
import { DEFAULT_SHARE, readShare } from '@/lib/divider';
import Link from 'next/link';
import { useRouter } from 'next/navigation';
import { memo, useEffect, useRef, useState } from 'react';
import { useLibrary } from '@/components/Library';
import { useRecorder } from '@/components/Recorder';
import { GrowingVine, LeafLine, PaperButton, PaperNote, RecordingHeading } from '@/components/RecordingPaper';
import { MicrophoneChoice, RecordingNote } from '@/components/RecordingOptions';
import { clock, readyNote, type Snapshot } from '@/lib/recording';
import { AskBox } from '@/components/AskBox';
import { BookmarkMarks } from '@/components/BookmarkMarks';
import { ConsentReminder } from '@/components/ConsentReminder';
import { copyForAI } from '@/components/Handoff';
import { LiveLanguage } from '@/components/LiveLanguage';
import { MyNotes } from '@/components/MyNotes';
import { UnsureDot } from '@/components/UnsureDot';
import { bookmarksByLine } from '@/lib/bookmarks';
import { CONFIDENCE_KEY, readFlag } from '@/lib/settings';

/** The lines so far: drawn again when one is added, not as the clock moves on */
const Lines = memo(function Lines({ lines, dots, bookmarks }: { lines: Snapshot['lines']; dots: boolean; bookmarks: number[] }) {
  const marks = bookmarksByLine(bookmarks, lines);
  const newest = Math.max(0, lines.length - 3);
  return lines.map((l, i) =>
    i >= newest ? (
      <PaperNote key={l.id} index={i}>
        <span className="line-time">{clock(l.start)}</span>
        <p>{l.text}{dots && <UnsureDot confidence={l.confidence} />}</p>
        <BookmarkMarks times={marks.get(l.id)} />
      </PaperNote>
    ) : (
      <div key={l.id} className="older-line">
        <span className="line-time">{clock(l.start)}</span>
        <div>
          <p>{l.text}{dots && <UnsureDot confidence={l.confidence} />}</p>
          <BookmarkMarks times={marks.get(l.id)} />
        </div>
      </div>
    ),
  );
});

export default function RecordPage() {
  const r = useRecorder();
  const { reload } = useLibrary();
  const router = useRouter();
  const live = r.live;
  const lines = live?.lines ?? [];
  const list = useRef<HTMLDivElement>(null);
  const [following, setFollowing] = useState(true);
  const [marked, setMarked] = useState<string | null>(null);
  // AE5b: My notes open beside the live transcript, with Ask under them
  const [notesOpen, setNotesOpen] = useState(true);
  // Parity: the transcript can be hidden too; the notes then have the whole width
  const [transcriptOpen, setTranscriptOpen] = useState(true);
  // AE5b: the divider between them, where it was last left
  const [share, setShare] = useState(DEFAULT_SHARE);
  useEffect(() => setShare(readShare()), []);
  // Parity: a dot beside lines the model was unsure of
  const [dots, setDots] = useState(false);
  useEffect(() => setDots(readFlag(CONFIDENCE_KEY, true)), []);

  // Follow the newest words until the person scrolls up; scrolling back down follows again
  useEffect(() => {
    const el = list.current;
    if (el && following) el.scrollTop = el.scrollHeight;
  }, [lines.length, live?.preview?.text, following, transcriptOpen]);

  useEffect(() => {
    if (!marked) return;
    const t = window.setTimeout(() => setMarked(null), 2500);
    return () => window.clearTimeout(t);
  }, [marked]);

  // Once saved (Stop here or in the floating recorder), the meeting opens
  const saved = r.saved;
  useEffect(() => {
    if (!saved) return;
    void reload();
    if (!saved.problem) router.push(`/meeting/?id=${encodeURIComponent(saved.meeting_id)}`);
  }, [saved, reload, router]);
  const stop = () => r.stop();

  if (!live) {
    return (
      <div className="record-page" data-testid="record">
        <LeafLine paused height={118} />
        {r.saved?.problem ? (
          <>
            <h1 className="rec-quiet-title">Saved, with a problem</h1>
            <RecordingNote text={r.saved.problem} />
            <Link className="text-link" href={`/meeting/?id=${encodeURIComponent(r.saved.meeting_id)}`}>
              Open the meeting
            </Link>
          </>
        ) : (
          <>
            <h1 className="rec-quiet-title">Nothing is recording</h1>
            <p className="rec-hint">
              Start a recording from <Link href="/">Home</Link>: tap the leaf.
            </p>
          </>
        )}
      </div>
    );
  }

  const paused = live.phase === 'paused';
  const saving = live.phase === 'saving' || live.phase === 'saved';
  const note = readyNote(live);
  return (
    <div className="record-page" data-testid="record" data-phase={live.phase}>
      <LeafLine paused={paused || saving} height={118} />
      <RecordingHeading paused={paused} seconds={live.seconds} />
      <div className="rec-controls">
        {paused ? (
          <PaperButton seed={1} onClick={() => void r.resume()} disabled={saving || r.busy}>
            Resume
          </PaperButton>
        ) : (
          <PaperButton seed={1} onClick={() => void r.pause()} disabled={saving || r.busy}>
            Pause
          </PaperButton>
        )}
        <PaperButton
          seed={3}
          onClick={() => {
            void r.bookmark().then((at) => at !== null && setMarked(`Bookmark at ${clock(at)}`));
          }}
          disabled={saving}
        >
          Bookmark
        </PaperButton>
        <PaperButton tone="stop" seed={5} onClick={() => void stop()} disabled={saving}>
          Stop
        </PaperButton>
      </div>
      <p className="rec-status" role="status" aria-live="polite">
        {saving ? 'Saving the recording: the last words are written out and the audio put together.' : (marked ?? '\u00a0')}
      </p>
      <div className="rec-options">
        <MicrophoneChoice during />
        {live.system_audio && <span className="rec-hint">and the computer&apos;s sound</span>}
        {live.service && <span className="rec-hint">The sound goes to {live.service} to be written down.</span>}
        {r.started?.transcript_only && <span className="rec-hint">Transcript only: no audio is kept.</span>}
      </div>
      {r.problem && <RecordingNote text={r.problem} />}
      {live.problems.map((p) => (
        <RecordingNote key={p} text={p} />
      ))}

      <ConsentReminder />
      <div className={`rec-body${notesOpen && transcriptOpen ? ' with-notes' : ''}`}>
      {transcriptOpen && (
      <section className="live-transcript" aria-label="Live transcript" style={notesOpen ? { flex: `${share} 1 0` } : undefined}>
        <div className="live-head">
          <LiveLanguage key={live.meeting_id} now={live.language ?? null} disabled={saving} />
          <button
            type="button"
            className="quiet-button"
            onClick={() => {
              setTranscriptOpen(false);
              setNotesOpen(true);
            }}
          >
            Hide transcript
          </button>
        </div>
        <div
          className="live-lines"
          ref={list}
          onScroll={(e) => {
            const el = e.currentTarget;
            setFollowing(el.scrollHeight - el.scrollTop - el.clientHeight < 40);
          }}
        >
          {lines.length === 0 && !note && <p className="rec-hint">Lines appear here a moment after someone speaks.</p>}
          <Lines lines={lines} dots={dots} bookmarks={live.bookmarks} />
          {live.preview && (
            <div className="live-preview" data-live-preview aria-hidden="true">
              <span className="line-time">{clock(live.preview.start)}</span>
              <p>{live.preview.text}</p>
            </div>
          )}
          {note && (
            <div className="ready-note" data-ready-note>
              <PaperNote index={1}>
                <span className="line-time">Getting ready</span>
                <p>{note}</p>
              </PaperNote>
            </div>
          )}
        </div>
        <GrowingVine seconds={live.seconds} />
      </section>
      )}
      {notesOpen && transcriptOpen && <Divider share={share} onShare={setShare} />}
      {notesOpen && (
        <aside className="rec-notes" aria-label="My notes and Ask" style={{ flex: `${100 - share} 1 0` }}>
          <div className="rec-notes-head">
            <h2 className="section-title">My notes</h2>
            <span className="rec-notes-actions">
              <button type="button" className="quiet-button" onClick={() => void copyForAI(live.meeting_id)}>
                Copy notes and transcript
              </button>
              <button type="button" className="quiet-button" onClick={() => {
                setNotesOpen(false);
                setTranscriptOpen(true);
              }}>
                Hide notes
              </button>
            </span>
          </div>
          <MyNotes meetingId={live.meeting_id} live />
          <AskBox meetingId={live.meeting_id} />
        </aside>
      )}
      </div>
      {!transcriptOpen && (
        <button type="button" className="text-link float-toggle" onClick={() => setTranscriptOpen(true)}>
          Show the transcript
        </button>
      )}
      {!notesOpen && (
        <button type="button" className="text-link float-toggle" onClick={() => setNotesOpen(true)}>
          Show my notes
        </button>
      )}
      {r.info && (
        <button type="button" className="text-link float-toggle" onClick={() => void r.setFloat(!r.info?.float_wanted)}>
          {r.info.float_wanted ? 'Hide the floating recorder' : 'Show the floating recorder'}
        </button>
      )}
    </div>
  );
}

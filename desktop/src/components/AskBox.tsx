'use client';

// Ask: a question about one meeting (on its page) or across meetings (on Home). The answer
// streams in, and its cited times are quiet links: on a meeting's page to that line, across
// meetings to the meeting at that moment. A time the model made up (no such line) stays plain
// text, and nothing in an answer can link anywhere else.

import { useEffect, useMemo, useRef, useState } from 'react';
import { useRouter } from 'next/navigation';
import { ask, cancelAsk, inApp, onAsk } from '@/lib/api';
import { parseBlocks } from '@/lib/markdown';
import { addToNote } from '@/lib/notes';
import { shortDate } from '@/lib/format';
import type { AskSource, Segment } from '@/lib/types';
import { Blocks, type OnTime } from './Markdown';

type Props = {
  /** The meeting asked about; null asks across the library */
  meetingId: string | null;
  /** That meeting's lines, so only times that are really there become links */
  segments?: Segment[];
  /** Goes to a line of that meeting */
  onLine?: (at: number) => void;
};

let asked = 0;

export function AskBox({ meetingId, segments, onLine }: Props) {
  const router = useRouter();
  const [open, setOpen] = useState(false);
  const [question, setQuestion] = useState('');
  const [answer, setAnswer] = useState('');
  const [sources, setSources] = useState<AskSource[]>([]);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const current = useRef<string | null>(null);
  // AE5b: "Add to note" puts the answer, with its question, after My notes
  const askedQuestion = useRef('');
  const [noted, setNoted] = useState<'no' | 'adding' | 'added'>('no');

  useEffect(() => {
    if (!inApp()) return;
    let live = true;
    let stop: (() => void) | null = null;
    onAsk((e) => {
      if (e.ask_id !== current.current) return;
      if (e.state === 'text') setAnswer((a) => a + (e.text ?? ''));
      if (e.state === 'done') {
        setAnswer(e.text ?? '');
        setSources(e.sources ?? []);
        setBusy(false);
      }
      if (e.state === 'failed') {
        setProblem(e.message ?? 'The question could not be answered.');
        setBusy(false);
      }
      if (e.state === 'cancelled') setBusy(false);
    }).then((unlisten) => {
      if (live) stop = unlisten;
      else unlisten();
    });
    return () => {
      live = false;
      stop?.();
      // Leaving the page or closing the box ends the answer in the core too
      if (current.current) void cancelAsk(current.current);
    };
  }, []);

  const submit = () => {
    const q = question.trim();
    if (!q || busy) return;
    asked += 1;
    const id = `ask-${Date.now()}-${asked}`;
    current.current = id;
    askedQuestion.current = q;
    setNoted('no');
    setAnswer('');
    setSources([]);
    setProblem(null);
    setBusy(true);
    ask(id, q, meetingId).catch((e) => {
      setProblem(String(e));
      setBusy(false);
    });
  };

  const stop = () => {
    if (current.current) void cancelAsk(current.current);
    setBusy(false);
  };

  // Times that are really in this meeting (to the second, as the core writes them)
  const starts = useMemo(() => new Set((segments ?? []).filter((s) => s.start != null).map((s) => Math.floor(s.start!))), [segments]);
  const onTime: OnTime = meetingId
    ? {
        can: (at, source) => source == null && at != null && starts.has(at),
        go: (at) => at != null && onLine?.(at),
      }
    : {
        // A meeting it was given, at a moment one of its lines starts (or the meeting as a whole)
        can: (at, source) => sources.some((s) => s.n === source && (at == null || s.starts.includes(at))),
        go: (at, source) => {
          const s = sources.find((x) => x.n === source);
          if (s) router.push(`/meeting/?id=${encodeURIComponent(s.meeting_id)}${at != null ? `&t=${at}` : ''}`);
        },
        label: (text, source) => {
          const s = sources.find((x) => x.n === source);
          return s ? `Open ${s.title}${text.includes(':') ? ` at ${text.split(' ')[1]}` : ''}` : text;
        },
      };
  const blocks = useMemo(() => parseBlocks(answer), [answer]);
  const what = meetingId ? 'Ask about this meeting' : 'Ask across your meetings';

  if (!open) {
    return (
      <div className="ask ask-closed">
        <button type="button" className="quiet-button" onClick={() => setOpen(true)} aria-expanded={false}>
          {what}
        </button>
      </div>
    );
  }
  return (
    <section className="ask" aria-label={what}>
      <form
        className="ask-form"
        onSubmit={(e) => {
          e.preventDefault();
          submit();
        }}
      >
        <label htmlFor={`ask-${meetingId ?? 'all'}`} className="ask-label">
          {what}
        </label>
        <div className="ask-row">
          <input
            id={`ask-${meetingId ?? 'all'}`}
            value={question}
            onChange={(e) => setQuestion(e.target.value)}
            placeholder={meetingId ? 'What did we decide about the benches?' : 'When did we last talk about the pond?'}
            autoComplete="off"
          />
          {busy ? (
            // Its own key: reusing this element as the submit button mid-click would ask again
            <button key="stop" type="button" className="quiet-button" onClick={stop}>
              Stop
            </button>
          ) : (
            <button key="ask" type="submit" className="paper-button" disabled={!question.trim()}>
              Ask
            </button>
          )}
          <button
            type="button"
            className="quiet-button"
            onClick={() => {
              if (busy) stop();
              setOpen(false);
            }}
            aria-label="Close Ask"
          >
            Close
          </button>
        </div>
      </form>
      {busy && !answer && (
        <p className="ask-wait" role="status">
          Reading
        </p>
      )}
      {problem && (
        <p className="summary-problem" role="alert">
          {problem}
        </p>
      )}
      {answer && (
        <div className="ask-answer" aria-live="polite">
          <Blocks blocks={blocks} onTime={onTime} />
          {sources.length > 0 && (
            <p className="ask-sources">
              From{' '}
              {sources.map((s, i) => (
                <span key={s.n}>
                  {i > 0 && ', '}
                  <button type="button" className="time-link" onClick={() => router.push(`/meeting/?id=${encodeURIComponent(s.meeting_id)}`)}>
                    M{s.n} {s.title}
                  </button>
                  {s.created_at && <span className="ask-date"> {shortDate(s.created_at)}</span>}
                </span>
              ))}
            </p>
          )}
          {!busy && <p className="ask-note">Written by the model from {meetingId ? 'this meeting' : 'these meetings'}; check what matters.</p>}
          {!busy && meetingId && (
            <p className="ask-note">
              {noted === 'added' ? (
                <span role="status">Added to My notes, marked as written by AI.</span>
              ) : (
                <button
                  type="button"
                  className="quiet-button"
                  disabled={noted === 'adding'}
                  onClick={() => {
                    setNoted('adding');
                    addToNote(meetingId, askedQuestion.current, answer)
                      .then(() => setNoted('added'))
                      .catch((e) => {
                        setNoted('no');
                        setProblem(String(e));
                      });
                  }}
                >
                  Add to note
                </button>
              )}
            </p>
          )}
        </div>
      )}
    </section>
  );
}

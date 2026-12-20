'use client';

// The transcript: each line with its time and speaker; a line can be edited (Enter saves, Escape
// leaves it), and a changed line says "Edited" and can be undone. "Check transcript" has the
// chosen model point out words it probably misheard; each fix is accepted or skipped, and the
// same fix in several lines can be accepted everywhere at once. Nothing changes without a yes.

import { useEffect, useMemo, useState } from 'react';
import { cancelCheck, checkTranscript, editLine, fixLine, getMeeting, inApp, onCheck, replaceEverywhere, undoLine } from '@/lib/api';
import { clock, speakerLabel } from '@/lib/format';
import type { Segment, Suggestion } from '@/lib/types';

type Props = {
  meetingId: string;
  segments: Segment[];
  lit: string | null;
  /** Read only (recorded on another device) */
  locked: boolean;
  onChange: (update: (segments: Segment[]) => Segment[]) => void;
};

type Check = { state: 'idle' | 'running' | 'done'; step: string | null; problem: string | null; found: Suggestion[] };

/** A line's words with the part to fix marked */
function Marked({ text, find }: { text: string; find: string }) {
  const at = text.indexOf(find);
  if (at < 0) return <>{text}</>;
  return (
    <>
      {text.slice(0, at)}
      <mark>{find}</mark>
      {text.slice(at + find.length)}
    </>
  );
}

export function Transcript({ meetingId, segments, lit, locked, onChange }: Props) {
  const [editing, setEditing] = useState<string | null>(null);
  const [draft, setDraft] = useState('');
  const [problem, setProblem] = useState<string | null>(null);
  const [check, setCheck] = useState<Check>({ state: 'idle', step: null, problem: null, found: [] });

  useEffect(() => {
    if (!inApp()) return;
    let live = true;
    let stop: (() => void) | null = null;
    onCheck((e) => {
      if (e.meeting_id !== meetingId) return;
      if (e.state === 'reading') setCheck((c) => ({ ...c, state: 'running', step: `Checking part ${e.part} of ${e.parts}` }));
      if (e.state === 'done') setCheck({ state: 'done', step: null, problem: null, found: e.suggestions ?? [] });
      if (e.state === 'failed') setCheck({ state: 'idle', step: null, problem: e.message ?? 'The check could not finish.', found: [] });
      if (e.state === 'cancelled') setCheck({ state: 'idle', step: null, problem: null, found: [] });
    }).then((unlisten) => {
      if (live) stop = unlisten;
      else unlisten();
    });
    return () => {
      live = false;
      stop?.();
    };
  }, [meetingId]);

  const setLine = (id: string, text: string, first: string | null) =>
    onChange((all) => all.map((s) => (s.id === id ? { ...s, text, edited_from: first } : s)));

  const save = async (s: Segment) => {
    const text = draft.trim();
    setEditing(null);
    if (!text || text === s.text) return;
    try {
      const first = await editLine(meetingId, s.id, text, s.text);
      setLine(s.id, text, first);
      setProblem(null);
    } catch (e) {
      setProblem(String(e));
    }
  };

  const undo = async (s: Segment) => {
    try {
      const first = await undoLine(meetingId, s.id);
      setLine(s.id, first, null);
    } catch (e) {
      setProblem(String(e));
    }
  };

  // How many open fixes share each change, so a repeated one can be accepted everywhere
  const kinds = useMemo(() => {
    const count = new Map<string, number>();
    for (const f of check.found) count.set(`${f.find}\u0000${f.replace}`, (count.get(`${f.find}\u0000${f.replace}`) ?? 0) + 1);
    return count;
  }, [check.found]);

  const drop = (keep: (f: Suggestion) => boolean) => setCheck((c) => ({ ...c, found: c.found.filter(keep) }));

  const accept = async (f: Suggestion) => {
    try {
      const text = await fixLine(meetingId, f.line_id, f.find, f.replace);
      const line = segments.find((s) => s.id === f.line_id);
      setLine(f.line_id, text, line?.edited_from ?? line?.text ?? null);
      drop((o) => o !== f);
    } catch (e) {
      setCheck((c) => ({ ...c, problem: String(e) }));
      drop((o) => o !== f);
    }
  };

  const acceptAll = async (f: Suggestion) => {
    try {
      await replaceEverywhere(meetingId, f.find, f.replace);
      // The lines as the core now has them (it decides what a whole word is)
      const fresh = await getMeeting(meetingId);
      if (fresh) onChange(() => fresh.segments);
      drop((o) => !(o.find === f.find && o.replace === f.replace));
    } catch (e) {
      setCheck((c) => ({ ...c, problem: String(e) }));
    }
  };

  const start = () => {
    setCheck({ state: 'running', step: 'Starting', problem: null, found: [] });
    checkTranscript(meetingId).catch((e) => setCheck({ state: 'idle', step: null, problem: String(e), found: [] }));
  };

  return (
    <section className="transcript" aria-label="Transcript">
      <div className="transcript-head">
        <h2 className="section-title">Transcript</h2>
        {!locked && segments.length > 0 && (
          <span className="summary-controls">
            {check.state === 'running' ? (
              <>
                <span className="summary-step" role="status">
                  {check.step}
                </span>
                <button type="button" className="quiet-button" onClick={() => void cancelCheck(meetingId)}>
                  Stop
                </button>
              </>
            ) : (
              <button type="button" className="quiet-button" onClick={start}>
                Check transcript
              </button>
            )}
          </span>
        )}
      </div>
      {(problem || check.problem) && (
        <p className="summary-problem" role="alert">
          {problem ?? check.problem}
        </p>
      )}
      {check.state === 'done' && (
        <div className="check" role="region" aria-label="Suggested fixes">
          {check.found.length === 0 ? (
            <p className="check-none">
              No likely mistakes found.{' '}
              <button type="button" className="quiet-button" onClick={() => setCheck({ state: 'idle', step: null, problem: null, found: [] })}>
                Close
              </button>
            </p>
          ) : (
            <>
              <p className="check-lede">
                {check.found.length === 1 ? 'One suggested fix' : `${check.found.length} suggested fixes`}. Nothing changes until you accept.
              </p>
              <ul className="check-list">
                {check.found.map((f) => {
                  const same = kinds.get(`${f.find}\u0000${f.replace}`) ?? 1;
                  return (
                    <li key={`${f.line_id}-${f.find}`} className="fix" aria-label={`${f.find} to ${f.replace}`}>
                      <div className="fix-line">
                        <time>{clock(f.start)}</time> <Marked text={f.line_text} find={f.find} />
                      </div>
                      <div className="fix-change">
                        <s>{f.find}</s> <span aria-hidden="true">to</span> <strong>{f.replace}</strong>
                        {f.reason && <span className="fix-why"> · {f.reason}</span>}
                      </div>
                      <div className="fix-actions">
                        <button type="button" className="paper-button" onClick={() => void accept(f)}>
                          Accept
                        </button>
                        {same > 1 && (
                          <button type="button" className="quiet-button" onClick={() => void acceptAll(f)}>
                            Accept all {same}
                          </button>
                        )}
                        <button type="button" className="quiet-button" onClick={() => drop((o) => o !== f)}>
                          Skip
                        </button>
                      </div>
                    </li>
                  );
                })}
              </ul>
            </>
          )}
        </div>
      )}
      {segments.length === 0 ? (
        <p className="empty">No transcript.</p>
      ) : (
        <ol className="lines">
          {segments.map((s) => {
            const who = speakerLabel(s);
            return (
              <li key={s.id} id={`line-${s.id}`} className="line" data-lit={lit === s.id} data-edited={!!s.edited_from}>
                <time>{clock(s.start)}</time>
                <span className="who" title={who ?? undefined}>
                  {who}
                </span>
                {editing === s.id ? (
                  <input
                    className="line-edit"
                    aria-label="Edit line"
                    value={draft}
                    autoFocus
                    onChange={(e) => setDraft(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') void save(s);
                      if (e.key === 'Escape') setEditing(null);
                    }}
                    onBlur={() => setEditing(null)}
                  />
                ) : (
                  <span className="line-text">
                    {s.text}
                    {!locked && (
                      <button
                        type="button"
                        className="line-pencil"
                        aria-label={`Edit the line at ${clock(s.start)}`}
                        onClick={() => {
                          setDraft(s.text);
                          setEditing(s.id);
                        }}
                      >
                        Edit
                      </button>
                    )}
                    {s.edited_from && (
                      <span className="edited">
                        <span title={`First: ${s.edited_from}`}>Edited</span>
                        {!locked && (
                          <button type="button" className="quiet-button" aria-label={`Undo the change at ${clock(s.start)}`} onClick={() => void undo(s)}>
                            Undo
                          </button>
                        )}
                      </span>
                    )}
                  </span>
                )}
              </li>
            );
          })}
        </ol>
      )}
    </section>
  );
}

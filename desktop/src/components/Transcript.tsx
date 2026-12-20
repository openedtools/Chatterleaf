'use client';

// The transcript: each line with its time and speaker. A line's words can be edited (Enter or
// leaving the field saves, Escape keeps it as it was); a changed line says "Edited" and can be
// undone. A line can be given to another speaker. "Check transcript" has the chosen model point
// out words it probably misheard: each finding can be accepted as it is, changed first, or
// skipped, and the same finding in several lines can be accepted at once and undone at once.
// Nothing changes without a yes.

import { useEffect, useMemo, useRef, useState } from 'react';
import { splitSpeaker } from '@/lib/speakers';
import { cancelCheck, checkTranscript, editLine, fixLine, getMeeting, inApp, lineSpeaker, onCheck, replaceInLines, restoreLines, undoLine } from '@/lib/api';
import { clock, speakerLabel } from '@/lib/format';
import type { LineChange, Segment, Suggestion } from '@/lib/types';

type Props = {
  meetingId: string;
  segments: Segment[];
  lit: string | null;
  /** Read only (recorded on another device) */
  locked: boolean;
  onChange: (update: (segments: Segment[]) => Segment[]) => void;
};

type Check = { state: 'idle' | 'running' | 'done'; step: string | null; problem: string | null; note: string | null; found: Suggestion[] };
type Batch = { changes: LineChange[]; find: string; replace: string };

const idle: Check = { state: 'idle', step: null, problem: null, note: null, found: [] };
const kindOf = (f: Suggestion) => `${f.find}\u0000${f.replace}`;
/** The line's choice for splitting its speaker from that line on */
const SPLIT = '__split';

/** Numbered speaker slots, the only ones that can be named or chosen */
export const isSlot = (key: string | null | undefined): key is string => !!key && /^S[1-9]\d*$/.test(key);

/** A line's words with the finding's own place marked (not the first look-alike) */
function Marked({ f }: { f: Suggestion }) {
  const rest = f.line_text.slice(f.lead.length + f.find.length);
  return (
    <>
      {f.lead}
      <mark>{f.find}</mark>
      {rest}
    </>
  );
}

function Finding({
  f,
  same,
  onAccept,
  onAcceptAll,
  onSkip,
}: {
  f: Suggestion;
  same: number;
  onAccept: (replace: string) => void;
  onAcceptAll: () => void;
  onSkip: () => void;
}) {
  const [changing, setChanging] = useState(false);
  const [replace, setReplace] = useState(f.replace);
  return (
    <li className="fix" aria-label={`${f.find} to ${f.replace}`}>
      <div className="fix-line">
        <time>{clock(f.start)}</time> <Marked f={f} />
      </div>
      <div className="fix-change">
        <s>{f.find}</s> <span aria-hidden="true">to</span>{' '}
        {changing ? (
          <input
            className="fix-input"
            aria-label="Change the fix"
            value={replace}
            autoFocus
            onChange={(e) => setReplace(e.target.value)}
            onKeyDown={(e) => {
              if (e.nativeEvent.isComposing) return;
              if (e.key === 'Enter' && replace.trim()) onAccept(replace.trim());
              if (e.key === 'Escape') {
                setReplace(f.replace);
                setChanging(false);
              }
            }}
          />
        ) : (
          <strong>{f.replace}</strong>
        )}
        {f.reason && <span className="fix-why"> · {f.reason}</span>}
      </div>
      <div className="fix-actions">
        <button type="button" className="paper-button" disabled={!replace.trim()} onClick={() => onAccept(replace.trim())}>
          Accept
        </button>
        {!changing && (
          <button type="button" className="quiet-button" onClick={() => setChanging(true)}>
            Change
          </button>
        )}
        {same > 1 && !changing && (
          <button type="button" className="quiet-button" onClick={onAcceptAll}>
            Accept all {same}
          </button>
        )}
        <button type="button" className="quiet-button" onClick={onSkip}>
          Skip
        </button>
      </div>
    </li>
  );
}

export function Transcript({ meetingId, segments, lit, locked, onChange }: Props) {
  const [editing, setEditing] = useState<string | null>(null);
  const [draft, setDraft] = useState('');
  const [moving, setMoving] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [check, setCheck] = useState<Check>(idle);
  const [batch, setBatch] = useState<Batch | null>(null);
  const editButtons = useRef(new Map<string, HTMLButtonElement>());
  // Escape was pressed: leaving the field must not save
  const dropping = useRef(false);

  useEffect(() => {
    if (!inApp()) return;
    let live = true;
    let stop: (() => void) | null = null;
    onCheck((e) => {
      if (e.meeting_id !== meetingId) return;
      if (e.state === 'reading') setCheck((c) => ({ ...c, state: 'running', step: `Checking part ${e.part} of ${e.parts}` }));
      if (e.state === 'done') setCheck({ ...idle, state: 'done', found: e.suggestions ?? [] });
      if (e.state === 'failed') setCheck({ ...idle, problem: e.message ?? 'The check could not finish.' });
      if (e.state === 'cancelled') setCheck(idle);
    }).then((unlisten) => {
      if (live) stop = unlisten;
      else unlisten();
    });
    return () => {
      live = false;
      stop?.();
    };
  }, [meetingId]);

  const refresh = async () => {
    const fresh = await getMeeting(meetingId);
    if (fresh) onChange(() => fresh.segments);
  };

  const setLine = (id: string, text: string, first: string | null) =>
    onChange((all) => all.map((s) => (s.id === id ? { ...s, text, edited_from: first } : s)));

  const backToButton = (id: string) => requestAnimationFrame(() => editButtons.current.get(id)?.focus());

  const save = async (s: Segment) => {
    const text = draft.trim();
    setEditing(null);
    if (!text || text === s.text.trim()) return;
    try {
      setLine(s.id, text, await editLine(meetingId, s.id, text, s.text));
      setProblem(null);
    } catch (e) {
      setProblem(String(e));
    }
  };

  const undo = async (s: Segment) => {
    try {
      setLine(s.id, await undoLine(meetingId, s.id), null);
    } catch (e) {
      setProblem(String(e));
    }
  };

  // Lines with numbered speakers, for moving a line; a new speaker is the next number
  const slots = useMemo(() => {
    const seen = new Map<string, string>();
    for (const s of segments) if (isSlot(s.speaker_key) && !seen.has(s.speaker_key)) seen.set(s.speaker_key, speakerLabel(s) ?? s.speaker_key);
    const next = `S${Math.max(0, ...[...seen.keys()].map((k) => Number(k.slice(1)))) + 1}`;
    return { list: [...seen].sort((a, b) => Number(a[0].slice(1)) - Number(b[0].slice(1))), next };
  }, [segments]);

  const moveLine = async (s: Segment, key: string) => {
    setMoving(null);
    if (key === s.speaker_key) return;
    // AE5b: this line and the speaker's later ones are someone else
    if (key === SPLIT) {
      try {
        await splitSpeaker(meetingId, s.id);
        await refresh();
        setProblem(null);
      } catch (e) {
        setProblem(String(e));
      }
      return;
    }
    try {
      const name = await lineSpeaker(meetingId, s.id, key);
      onChange((all) => all.map((l) => (l.id === s.id ? { ...l, speaker_key: key, speaker_name: name } : l)));
    } catch (e) {
      setProblem(String(e));
    }
  };

  // Open findings per change, so a repeated one can be accepted at once
  const kinds = useMemo(() => {
    const count = new Map<string, number>();
    for (const f of check.found) count.set(kindOf(f), (count.get(kindOf(f)) ?? 0) + 1);
    return count;
  }, [check.found]);

  const drop = (keep: (f: Suggestion) => boolean) => setCheck((c) => ({ ...c, found: c.found.filter(keep) }));

  const accept = async (f: Suggestion, replace: string) => {
    try {
      const text = await fixLine(meetingId, f.line_id, f.find, replace, f.at);
      const line = segments.find((s) => s.id === f.line_id);
      setLine(f.line_id, text, line?.edited_from ?? line?.text ?? null);
      drop((o) => o !== f);
    } catch (e) {
      setCheck((c) => ({ ...c, problem: String(e) }));
    }
  };

  const acceptAll = async (f: Suggestion) => {
    const flagged = check.found.filter((o) => kindOf(o) === kindOf(f));
    try {
      const changes = await replaceInLines(
        meetingId,
        f.find,
        f.replace,
        flagged.map((o) => o.line_id),
      );
      const changed = new Set(changes.map((c) => c.line_id));
      const byId = new Map(changes.map((c) => [c.line_id, c]));
      onChange((all) => all.map((s) => (byId.has(s.id) ? { ...s, text: byId.get(s.id)!.now, edited_from: byId.get(s.id)!.was_first ?? byId.get(s.id)!.was } : s)));
      const left = flagged.filter((o) => !changed.has(o.line_id)).length;
      drop((o) => !(kindOf(o) === kindOf(f) && changed.has(o.line_id)));
      setCheck((c) => ({
        ...c,
        problem: null,
        note: left ? `${left === 1 ? 'One line' : `${left} lines`} no longer had those words, so ${left === 1 ? 'it was' : 'they were'} left as ${left === 1 ? 'it is' : 'they are'}.` : null,
      }));
      if (changes.length) setBatch({ changes, find: f.find, replace: f.replace });
    } catch (e) {
      setCheck((c) => ({ ...c, problem: String(e) }));
    }
  };

  const undoBatch = async () => {
    if (!batch) return;
    try {
      const back = await restoreLines(meetingId, batch.changes);
      setBatch(null);
      await refresh();
      if (back.length < batch.changes.length) setProblem('Some of those lines were changed again meanwhile, so they were left as they are.');
    } catch (e) {
      setProblem(String(e));
    }
  };

  const start = () => {
    setBatch(null);
    setCheck({ ...idle, state: 'running', step: 'Starting' });
    checkTranscript(meetingId).catch((e) => setCheck({ ...idle, problem: String(e) }));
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
      {batch && (
        <p className="check-batch" role="status">
          Changed {batch.changes.length === 1 ? 'one line' : `${batch.changes.length} lines`}: {batch.find} to {batch.replace}.{' '}
          <button type="button" className="quiet-button" onClick={() => void undoBatch()}>
            Undo all
          </button>
        </p>
      )}
      {check.state === 'done' && (
        <div className="check" role="region" aria-label="Suggested fixes">
          {check.note && <p className="check-lede">{check.note}</p>}
          {check.found.length === 0 ? (
            <p className="check-none">
              No likely mistakes left.{' '}
              <button type="button" className="quiet-button" onClick={() => setCheck(idle)}>
                Close
              </button>
            </p>
          ) : (
            <>
              <p className="check-lede">
                {check.found.length === 1 ? 'One suggested fix' : `${check.found.length} suggested fixes`}. Nothing changes until you accept.
              </p>
              <ul className="check-list">
                {check.found.map((f) => (
                  <Finding
                    key={`${f.line_id}-${f.at}`}
                    f={f}
                    same={kinds.get(kindOf(f)) ?? 1}
                    onAccept={(replace) => void accept(f, replace)}
                    onAcceptAll={() => void acceptAll(f)}
                    onSkip={() => drop((o) => o !== f)}
                  />
                ))}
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
                {moving === s.id ? (
                  <select
                    className="line-speaker"
                    aria-label={`Speaker of the line at ${clock(s.start)}`}
                    autoFocus
                    value={s.speaker_key ?? ''}
                    onChange={(e) => void moveLine(s, e.target.value)}
                    onBlur={() => setMoving(null)}
                    onKeyDown={(e) => e.key === 'Escape' && setMoving(null)}
                  >
                    {!isSlot(s.speaker_key) && <option value={s.speaker_key ?? ''}>{who ?? 'No speaker'}</option>}
                    {slots.list.map(([key, label]) => (
                      <option key={key} value={key}>
                        {label}
                      </option>
                    ))}
                    <option value={slots.next}>New speaker</option>
                    {isSlot(s.speaker_key) && segments.some((l) => l.speaker_key === s.speaker_key && (l.start ?? 0) < (s.start ?? 0)) && (
                      <option value={SPLIT}>From here on, a new speaker</option>
                    )}
                  </select>
                ) : !locked ? (
                  <button type="button" className="who who-button" title={who ?? undefined} aria-label={`Change who said the line at ${clock(s.start)}`} onClick={() => setMoving(s.id)}>
                    {who ?? 'Speaker'}
                  </button>
                ) : (
                  <span className="who" title={who ?? undefined}>
                    {who}
                  </span>
                )}
                {editing === s.id ? (
                  <input
                    className="line-edit"
                    aria-label="Edit line"
                    value={draft}
                    autoFocus
                    onChange={(e) => setDraft(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.nativeEvent.isComposing) return;
                      if (e.key === 'Enter') {
                        dropping.current = true;
                        void save(s);
                        backToButton(s.id);
                      }
                      if (e.key === 'Escape') {
                        dropping.current = true;
                        setEditing(null);
                        backToButton(s.id);
                      }
                    }}
                    onBlur={() => {
                      if (dropping.current) dropping.current = false;
                      else void save(s);
                    }}
                  />
                ) : (
                  <span className="line-text">
                    {s.text}
                    {!locked && (
                      <button
                        type="button"
                        className="line-pencil"
                        ref={(el) => {
                          if (el) editButtons.current.set(s.id, el);
                          else editButtons.current.delete(s.id);
                        }}
                        aria-label={`Edit the line at ${clock(s.start)}`}
                        onClick={() => {
                          dropping.current = false;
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

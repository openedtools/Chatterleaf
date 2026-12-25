'use client';

// The transcript: each line with its time and speaker. A line's words can be edited (Enter or
// leaving the field saves, Escape keeps it as it was); a changed line says "Edited" and can be
// undone. A line can be given to another speaker. "Check transcript" has the chosen model point
// out words it probably misheard: each finding can be accepted as it is, changed first, or
// skipped, and the same finding in several lines can be accepted at once and undone at once.
// "Replace everywhere" makes the same change in every line of the meeting, also undone at once.
// Nothing changes without a yes.

import { memo, useEffect, useMemo, useRef, useState } from 'react';
import { splitSpeaker } from '@/lib/speakers';
import { BookmarkMarks } from './BookmarkMarks';
import { PaperScrap } from './PaperScrap';
import { cancelCheck, checkTranscript, editLine, fixLine, getMeeting, inApp, lineSpeaker, onCheck, replaceEverywhere, replaceInLines, restoreLines, undoLine } from '@/lib/api';
import { clock, speakerLabel } from '@/lib/format';
import { bookmarksByLine, bookmarkTimes } from '@/lib/bookmarks';
import type { LineChange, Part, Segment, Suggestion } from '@/lib/types';
import { continuedLabel, holdsWords, readingParagraphs } from '@/lib/meetings';

type Props = {
  meetingId: string;
  segments: Segment[];
  lit: string | null;
  /** Read only (recorded on another device) */
  locked: boolean;
  onChange: (update: (segments: Segment[]) => Segment[]) => void;
  /** AE6: the continued parts, each with a divider saying when it was recorded */
  parts?: Part[];
  /** AE6: when the meeting began, so a part on the same day says only its time */
  createdAt?: string | null;
  /** The meeting's notes, which hold its bookmarks */
  notes?: string | null;
  /** AE6: lines still being read in pages */
  more?: number;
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
  onEverywhere,
  onSkip,
}: {
  f: Suggestion;
  same: number;
  onAccept: (replace: string) => void;
  onAcceptAll: () => void;
  /** Set when other lines have the same words */
  onEverywhere: (() => void) | null;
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
        {onEverywhere && !changing && (
          <button type="button" className="quiet-button" title="In every line of this meeting, whole words only. Undo all takes it back." onClick={onEverywhere}>
            Replace everywhere
          </button>
        )}
        <button type="button" className="quiet-button" onClick={onSkip}>
          Skip
        </button>
      </div>
    </li>
  );
}

/** Drawn again only when its own lines change: not for each word of a summary arriving beside it */
export const Transcript = memo(function Transcript({ meetingId, segments, lit, locked, onChange, parts = [], createdAt = null, notes = null, more = 0 }: Props) {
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

  // AE6: lines of one speaker with short pauses read as one paragraph
  const paragraphs = useMemo(() => readingParagraphs(segments, parts), [segments, parts]);

  // While pages are still being read, one past the last line may belong to a line not here yet
  const marks = useMemo(() => {
    const last = segments[segments.length - 1]?.start ?? 0;
    return bookmarksByLine(bookmarkTimes(notes).filter((t) => more === 0 || t < last), segments);
  }, [notes, segments, more]);

  /** AE6: a paragraph's speaker changed: every line in it goes to the new speaker */
  const moveParagraph = async (lines: Segment[], key: string) => {
    const first = lines[0];
    if (key === SPLIT || lines.length === 1) return moveLine(first, key);
    setMoving(null);
    // Lines read together by name may still have their own speaker keys: each one moves
    const moving = lines.filter((l) => l.speaker_key !== key);
    if (moving.length === 0) return;
    try {
      const names = new Map<string, string | null>();
      for (const l of moving) names.set(l.id, await lineSpeaker(meetingId, l.id, key));
      onChange((all) => all.map((l) => (names.has(l.id) ? { ...l, speaker_key: key, speaker_name: names.get(l.id) ?? null } : l)));
    } catch (e) {
      setProblem(String(e));
      await refresh().catch(() => {});
    }
  };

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

  /** The same change in every line, flagged or not */
  const everywhere = async (f: Suggestion) => {
    try {
      const changes = await replaceEverywhere(meetingId, f.find, f.replace);
      const byId = new Map(changes.map((c) => [c.line_id, c]));
      onChange((all) => all.map((s) => (byId.has(s.id) ? { ...s, text: byId.get(s.id)!.now, edited_from: byId.get(s.id)!.was_first ?? byId.get(s.id)!.was } : s)));
      drop((o) => !(kindOf(o) === kindOf(f) && byId.has(o.line_id)));
      setCheck((c) => ({ ...c, problem: null, note: changes.length ? null : 'No line has those words any more, so nothing was changed.' }));
      if (changes.length) setBatch({ changes, find: f.find, replace: f.replace });
    } catch (e) {
      setCheck((c) => ({ ...c, problem: String(e) }));
    }
  };

  /** Finds whose words also stand in lines the check did not flag (or lines not read in yet) */
  const wider = useMemo(() => {
    const out = new Set<string>();
    for (const f of check.found) {
      if (out.has(kindOf(f))) continue;
      const flagged = new Set(check.found.filter((o) => kindOf(o) === kindOf(f)).map((o) => o.line_id));
      if (more > 0 || segments.some((s) => !flagged.has(s.id) && holdsWords(s.text, f.find))) out.add(kindOf(f));
    }
    return out;
  }, [check.found, segments, more]);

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
                    onEverywhere={wider.has(kindOf(f)) ? () => void everywhere(f) : null}
                    onSkip={() => drop((o) => o !== f)}
                  />
                ))}
              </ul>
            </>
          )}
        </div>
      )}
      {segments.length === 0 ? (
        <div className="nothing-yet">
          <PaperScrap seed={5} />
          <p className="empty">No transcript.</p>
        </div>
      ) : (
        <>
        <ol className="lines">
          {paragraphs.map((p) => {
            const s = p.lines[0];
            const who = p.speaker;
            return [
              p.part && (
                <li key={`part-${p.part.part}`} role="separator" className="part-divider">
                  {continuedLabel(p.part.started_at, createdAt)}
                </li>
              ),
              // The paragraph carries its first line's id (a later line's own span carries its id)
              <li key={s.id} id={`line-${s.id}`} className="line paragraph" data-lit={p.lines.some((l) => l.id === lit)} data-edited={!!s.edited_from}>
                <time>{clock(p.start)}</time>
                {moving === s.id ? (
                  <select
                    className="line-speaker"
                    aria-label={`Speaker of the line at ${clock(s.start)}`}
                    autoFocus
                    value={s.speaker_key ?? ''}
                    onChange={(e) => void moveParagraph(p.lines, e.target.value)}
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
                <span className="line-text paragraph-lines">
                  {p.lines.map((l, n) => (
                    <span key={l.id} id={n > 0 ? `line-${l.id}` : undefined} className="paragraph-line" data-lit={p.lines.length > 1 && lit === l.id} data-edited={!!l.edited_from}>
                      {n > 0 && ' '}
                      {editing === l.id ? (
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
                              void save(l);
                              backToButton(l.id);
                            }
                            if (e.key === 'Escape') {
                              dropping.current = true;
                              setEditing(null);
                              backToButton(l.id);
                            }
                          }}
                          onBlur={() => {
                            if (dropping.current) dropping.current = false;
                            else void save(l);
                          }}
                        />
                      ) : (
                        <>
                          {l.text}
                          {!locked && (
                            <button
                              type="button"
                              className="line-pencil"
                              ref={(el) => {
                                if (el) editButtons.current.set(l.id, el);
                                else editButtons.current.delete(l.id);
                              }}
                              aria-label={`Edit the line at ${clock(l.start)}`}
                              title={p.lines.length > 1 ? `Edit the line at ${clock(l.start)}` : undefined}
                              onClick={() => {
                                dropping.current = false;
                                setDraft(l.text);
                                setEditing(l.id);
                              }}
                            >
                              Edit
                            </button>
                          )}
                          {l.edited_from && (
                            <span className="edited">
                              <span title={`First: ${l.edited_from}`}>Edited</span>
                              {!locked && (
                                <button type="button" className="quiet-button" aria-label={`Undo the change at ${clock(l.start)}`} onClick={() => void undo(l)}>
                                  Undo
                                </button>
                              )}
                            </span>
                          )}
                        </>
                      )}
                    </span>
                  ))}
                  <BookmarkMarks times={p.lines.flatMap((l) => marks.get(l.id) ?? [])} />
                </span>
              </li>,
            ];
          })}
        </ol>
        {more > 0 && (
          <p className="lines-loading" role="status">
            Loading {more === 1 ? 'one more line' : `${more} more lines`}…
          </p>
        )}
        </>
      )}
    </section>
  );
});

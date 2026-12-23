'use client';

// Who was at a meeting, recorded or not: those named in the transcript, and anyone added here by
// typing a name. Before you meet and the people map read the same list.

import { useEffect, useRef, useState } from 'react';
import { listPeople, problemText } from '@/lib/api';
import { speakers, type Speaker } from '@/lib/speakers';
import { addAttendee, namesIn, removeAttendee, toNotes, whoWasThere } from '@/lib/typed';

export function WhoWasThere({ meetingId, elsewhere, changed, onPeople }: { meetingId: string; elsewhere: boolean; /** Read again when this changes (a speaker was named) */ changed: unknown; onPeople: (names: string[]) => void }) {
  const [all, setAll] = useState<Speaker[]>([]);
  const [adding, setAdding] = useState(false);
  const [name, setName] = useState('');
  const [known, setKnown] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const field = useRef<HTMLInputElement>(null);
  const tell = useRef(onPeople);
  tell.current = onPeople;

  useEffect(() => {
    let live = true;
    speakers(meetingId)
      .then((s) => live && setAll(s))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [meetingId, changed]);
  const there = whoWasThere(all);
  const names = there.map((p) => p.name).join('\n');
  useEffect(() => tell.current(names ? names.split('\n') : []), [names]);
  useEffect(() => {
    if (!adding) return;
    listPeople()
      .then((p) => setKnown(p.filter((one) => !one.is_me).map((one) => one.name)))
      .catch(() => setKnown([]));
  }, [adding]);

  const change = async (ask: () => Promise<Speaker[]>) => {
    setBusy(true);
    setProblem(null);
    try {
      setAll(await ask());
      return true;
    } catch (e) {
      setProblem(problemText(e));
      return false;
    } finally {
      setBusy(false);
    }
  };
  // Every name typed is kept, by Enter or by going elsewhere, one after another
  const turn = useRef<Promise<unknown>>(Promise.resolve());
  const add = (left: boolean) => {
    const typed = name.trim();
    if (left) setAdding(false);
    if (!typed) return;
    // Ready for the next name at once
    setName('');
    turn.current = turn.current.then(async () => {
      const kept = await change(async () => {
        let now: Speaker[] = [];
        for (const one of namesIn(typed, known)) now = await addAttendee(meetingId, one);
        return now;
      });
      if (kept) return;
      // Back in the field, unless another name is there by now
      setAdding(true);
      setName((n) => n || typed);
    });
  };
  if (elsewhere && there.length === 0) return null;
  return (
    <div className="who-there" role="group" aria-label="Who was there">
      <span className="who-there-label">With</span>
      {there.map((p) => (
        <span key={p.key} className="who-there-name">
          {p.name}
          {!p.spoke && !elsewhere && (
            <button type="button" aria-label={`${p.name} was not there`} disabled={busy} onClick={() => void change(() => removeAttendee(meetingId, p.key))}>
              &times;
            </button>
          )}
        </span>
      ))}
      {!elsewhere &&
        (adding ? (
          <form
            onSubmit={(e) => {
              e.preventDefault();
              add(false);
            }}
          >
            <input
              ref={field}
              autoFocus
              autoComplete="off"
              list="who-there-names"
              aria-label="Who was there"
              placeholder="Name, then Enter"
              value={name}
              onChange={(e) => {
                setName(e.target.value);
                setProblem(null);
              }}
              onKeyDown={(e) => {
                if (e.key === 'Escape') {
                  e.preventDefault();
                  setName('');
                  setAdding(false);
                  toNotes();
                }
              }}
              onBlur={(e) => {
                // Another app in front is not going elsewhere
                if (document.activeElement !== e.target) add(true);
              }}
            />
            <datalist id="who-there-names">
              {known
                .filter((n) => !there.some((p) => p.name === n))
                .map((n) => (
                  <option key={n} value={n} />
                ))}
            </datalist>
          </form>
        ) : (
          <button type="button" className="quiet-button" onClick={() => setAdding(true)}>
            {there.length ? 'Add someone' : 'Who was there?'}
          </button>
        ))}
      {problem && (
        <span className="side-problem" role="alert">
          {problem}
        </span>
      )}
    </div>
  );
}

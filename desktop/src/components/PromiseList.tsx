'use client';

// Promises as a list to tick (a prototype): the words, when it is due as the summary says it, and
// the meeting and moment it came from.

import Link from 'next/link';
import { useCallback, useEffect, useState } from 'react';
import { problemText } from '@/lib/api';
import { clock, shortDate } from '@/lib/format';
import { meetingHref } from '@/lib/peopleMap';
import { isDone, markDone, promiseKey, readDone, type Done, type Promised } from '@/lib/promises';
import { dueDay, isOverdue, tickNote } from '@/lib/typed';

/** Which are done, and a way to change one */
export function useDone() {
  const [done, setDone] = useState<Done>({});
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => setDone(readDone()), []);
  const mark = useCallback((p: Promised, yes: boolean) => {
    if (p.line && !p.fixed) {
      // The note holds this tick; shown at once, and put back if the note refuses it
      const show = (on: boolean) => setDone((d) => ({ ...d, [promiseKey(p)]: on ? new Date().toISOString() : '' }));
      show(yes);
      setProblem(null);
      tickNote(p.meeting.id, p.line, p.nth ?? 0, yes).catch((e) => {
        show(!yes);
        setProblem(problemText(e));
      });
      return;
    }
    const r = markDone(p, yes);
    // Only this one changes: ticks a note holds are not in this storage
    const key = promiseKey(p);
    setDone(({ [key]: _, ...rest }) => (key in r.done ? { ...rest, [key]: r.done[key] } : rest));
    setProblem(r.kept ? null : 'This tick could not be saved, so it is gone when the app closes.');
  }, []);
  return { done, mark, problem };
}

export function PromiseList({ promises, done, onMark, label, owners = false }: { promises: Promised[]; done: Done; onMark: (p: Promised, yes: boolean) => void; label: string; /** Say whose each one is */ owners?: boolean }) {
  return (
    <ul className="promise-list" aria-label={label}>
      {promises.map((p, i) => {
        const yes = isDone(p, done);
        const late = !yes && isOverdue(p.due, p.meeting.created_at);
        return (
          <li key={`${promiseKey(p)}-${i}`} data-done={yes}>
            <label>
              <input type="checkbox" checked={yes} onChange={(e) => onMark(p, e.target.checked)} />
              <span className="promise-task">{p.task}</span>
            </label>
            <span className="model-note promise-from">
              {owners && p.by.length > 0 && <strong>{p.by.map((b) => b.name).join(' and ')}</strong>}
              {p.due && <span className="promise-due" data-late={late}>{late ? `Overdue since ${shortDate(dueDay(p.due, p.meeting.created_at)!.toISOString())}` : `Due ${p.due}`}</span>}
              <Link href={meetingHref(p.meeting.id, p.at)} aria-label={`${p.meeting.title}${p.at != null ? `, at ${clock(p.at)}` : ''}`}>
                {p.meeting.title}
                {p.at != null && ` ${clock(p.at)}`}
              </Link>
              {p.meeting.created_at && <span>{shortDate(p.meeting.created_at)}</span>}
            </span>
          </li>
        );
      })}
    </ul>
  );
}

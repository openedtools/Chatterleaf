'use client';

// Promises as a list to tick (a prototype): the words, when it is due as the summary says it, and
// the meeting and moment it came from.

import Link from 'next/link';
import { useCallback, useEffect, useState } from 'react';
import { clock, shortDate } from '@/lib/format';
import { meetingHref } from '@/lib/peopleMap';
import { markDone, promiseKey, readDone, type Done, type Promised } from '@/lib/promises';

/** Which are done, and a way to change one */
export function useDone() {
  const [done, setDone] = useState<Done>({});
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => setDone(readDone()), []);
  const mark = useCallback((p: Promised, yes: boolean) => {
    const r = markDone(p, yes);
    setDone(r.done);
    setProblem(r.kept ? null : 'This tick could not be saved, so it is gone when the app closes.');
  }, []);
  return { done, mark, problem };
}

export function PromiseList({ promises, done, onMark, label }: { promises: Promised[]; done: Done; onMark: (p: Promised, yes: boolean) => void; label: string }) {
  return (
    <ul className="promise-list" aria-label={label}>
      {promises.map((p, i) => {
        const yes = !!done[promiseKey(p)];
        return (
          <li key={`${promiseKey(p)}-${i}`} data-done={yes}>
            <label>
              <input type="checkbox" checked={yes} onChange={(e) => onMark(p, e.target.checked)} />
              <span className="promise-task">{p.task}</span>
            </label>
            <span className="model-note promise-from">
              {p.due && <span className="promise-due">Due {p.due}</span>}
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

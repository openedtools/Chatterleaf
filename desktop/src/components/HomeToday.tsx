'use client';

// What Home knows before any recording: what you promised and have not done, the late first, and
// the people you met last, each a click from where you left off. Read from the library, as the
// Promises page is; nothing shows until there is something to show.

import Link from 'next/link';
import { useEffect, useMemo, useState } from 'react';
import { inApp, listPeople } from '@/lib/api';
import { allPromises, beforeHref, groups, homePromises, isDone, promiseKey, type Promised, type Promises } from '@/lib/promises';
import type { Person } from '@/lib/types';
import { useLibrary } from './Library';
import { PromiseList, useDone } from './PromiseList';

const PEOPLE = 5;

export function HomeToday() {
  const { listing } = useLibrary();
  const [all, setAll] = useState<Promises | null>(null);
  const [people, setPeople] = useState<Person[]>([]);
  const { done, mark, problem } = useDone();
  // Ticked here stays in sight until the page is left, so a slip can be taken back
  const [ticked, setTicked] = useState<Set<string>>(new Set());
  useEffect(() => {
    if (!inApp() || !listing) return;
    let live = true;
    allPromises().then((p) => live && setAll(p), () => {});
    listPeople().then((p) => live && setPeople(p.filter((one) => !one.is_me && one.last_met)), () => {});
    return () => {
      live = false;
    };
  }, [listing]);
  const { shown, open } = useMemo(() => homePromises(all, done, ticked), [all, done, ticked]);
  // How many each person has not done
  const owed = useMemo(() => new Map((all ? groups(all, done, { who: 'others', days: 90, done: false }) : []).flatMap((g) => (g.id ? [[g.id, g.promises.length] as const] : []))), [all, done]);
  const recent = useMemo(() => [...people].sort((a, b) => (b.last_met ?? '').localeCompare(a.last_met ?? '') || a.name.localeCompare(b.name)).slice(0, PEOPLE), [people]);
  if (!shown.length && !recent.length) return null;
  const tick = (p: Promised, yes: boolean) => {
    if (yes) setTicked((t) => new Set(t).add(promiseKey(p)));
    mark(p, yes);
  };
  const hidden = open - shown.filter((p) => !isDone(p, done)).length;
  return (
    <div className="home-today">
      {shown.length > 0 && (
        <section aria-label="You promised">
          <h2 className="part-title">You promised</h2>
          <PromiseList promises={shown} done={done} onMark={tick} label="What you promised" />
          {problem && (
            <p className="problem" role="alert">
              {problem}
            </p>
          )}
          <Link className="text-link" href="/promises/">
            {hidden > 0 ? `${hidden} more, and everyone else\u2019s` : 'Everyone\u2019s promises'}
          </Link>
        </section>
      )}
      {recent.length > 0 && (
        <section aria-label="Before you meet">
          <h2 className="part-title">Before you meet</h2>
          <ul className="home-people">
            {recent.map((p) => (
              <li key={p.id}>
                <Link href={beforeHref([p.id])}>{p.name}</Link>
                {!!owed.get(p.id) && <span className="model-note">{owed.get(p.id)} open</span>}
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}

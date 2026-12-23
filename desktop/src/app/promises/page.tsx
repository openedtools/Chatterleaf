'use client';

// Promises (a prototype): everything anyone took on, in every meeting, on one page, to tick when it
// is done; and Before you meet (?view=before&with=<ids>). Both are read from the notes and
// summaries already there: no AI is asked.

import Link from 'next/link';
import { useSearchParams } from 'next/navigation';
import { Suspense, useCallback, useEffect, useMemo, useState } from 'react';
import { BeforeYouMeet } from '@/components/BeforeYouMeet';
import { PaperScrap } from '@/components/PaperScrap';
import { PromiseList, useDone } from '@/components/PromiseList';
import { problemText } from '@/lib/api';
import { count, personHref } from '@/lib/peopleMap';
import { allPromises, beforeHref, groups, isDone, type Choice, type Promises } from '@/lib/promises';

export default function PromisesPage() {
  return (
    <Suspense fallback={null}>
      <Page />
    </Suspense>
  );
}

function Page() {
  const params = useSearchParams();
  const before = params.get('view') === 'before';
  const chosen = useMemo(() => (params.get('with') ?? '').split(',').filter(Boolean), [params]);
  const choose = useCallback((ids: string[]) => window.history.replaceState(null, '', beforeHref(ids)), []);
  return (
    <div className="models promises">
      <h1>Promises</h1>
      <nav className="people-views" aria-label="Ways to see promises">
        <Link href="/promises/" aria-current={before ? undefined : 'page'}>
          Everything
        </Link>
        <Link href={beforeHref([])} aria-current={before ? 'page' : undefined}>
          Before you meet
        </Link>
      </nav>
      {before ? <BeforeYouMeet chosen={chosen} onChoose={choose} /> : <Everything />}
    </div>
  );
}

function Everything() {
  const [all, setAll] = useState<Promises | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [choice, setChoice] = useState<Choice>({ who: 'all', days: 90, done: false });
  const { done, mark, problem: tickProblem } = useDone();
  /** What was ticked last, to take back */
  const [last, setLast] = useState<Promises['promises'][number] | null>(null);
  useEffect(() => {
    allPromises()
      .then(setAll)
      .catch((e) => setProblem(problemText(e)));
  }, []);
  const shown = useMemo(() => (all ? groups(all, done, choice) : []), [all, done, choice]);
  const older = useMemo(() => {
    if (!all || choice.days === 0) return 0;
    const n = (days: number) => groups(all, done, { ...choice, days }).reduce((sum, g) => sum + g.promises.length, 0);
    return n(0) - n(choice.days);
  }, [all, done, choice]);
  const change = (part: Partial<Choice>) => setChoice((c) => ({ ...c, ...part }));

  return (
    <>
      <p className="lede">What everyone agreed to do, from your notes and the summaries of all your meetings. Ticking a line from your notes ticks it there too; other ticks stay on this computer.</p>
      {(problem ?? tickProblem) && (
        <p className="problem" role="alert">
          {problem ?? tickProblem}
        </p>
      )}
      {all && all.promises.length > 0 && (
        <div className="people-tools">
          {all.me && (
            <label>
              Whose{' '}
              <select value={choice.who} onChange={(e) => change({ who: e.target.value as Choice['who'] })}>
                <option value="all">Everyone</option>
                <option value="me">Yours</option>
                <option value="others">Other people</option>
              </select>
            </label>
          )}
          <label>
            From{' '}
            <select value={choice.days} onChange={(e) => change({ days: Number(e.target.value) })}>
              <option value={30}>the last 30 days</option>
              <option value={90}>the last 90 days</option>
              <option value={0}>every meeting</option>
            </select>
          </label>
          <label>
            <input type="checkbox" checked={choice.done} onChange={(e) => change({ done: e.target.checked })} /> Show done
          </label>
        </div>
      )}
      <p className="model-note promise-said" role="status">
        {last && isDone(last, done) && (
          <>
            Done: {last.task}{' '}
            <button
              type="button"
              className="quiet-button"
              onClick={() => {
                mark(last, false);
                setLast(null);
              }}
            >
              Undo
            </button>
          </>
        )}
      </p>
      {shown.map((g) => (
        <section key={g.key} className="promise-group" aria-label={g.mine ? 'You' : g.name}>
          <h2 className="section-title">
            {g.mine ? 'You' : g.id ? <Link href={personHref(g.id)}>{g.name}</Link> : g.name}
            <span className="model-note"> {g.promises.length}</span>
          </h2>
          <PromiseList
            promises={g.promises}
            done={done}
            label={g.mine ? 'What you promised' : `What ${g.name} promised`}
            onMark={(p, yes) => {
              mark(p, yes);
              setLast(yes ? p : null);
            }}
          />
        </section>
      ))}
      {all && shown.length === 0 && (
        <div className="nothing-yet">
          <PaperScrap seed={8} />
          <p>{all.promises.length === 0 ? 'No promises yet. In a meeting\u2019s notes, use Promise to mark a line. Action items in summaries show here too.' : 'Nothing open here.'}</p>
        </div>
      )}
      {older > 0 && (
        <button type="button" className="quiet-button" onClick={() => change({ days: 0 })}>
          {count(older, 'older one')}
        </button>
      )}
    </>
  );
}

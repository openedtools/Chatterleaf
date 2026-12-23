'use client';

// Before you meet (a prototype): choose who, and one sheet says where you left off: what they and
// you took on and have not ticked, what was decided the last times, and what you talk about. It is
// all read from the library; no AI is asked and nothing is sent.

import Link from 'next/link';
import { useEffect, useMemo, useState } from 'react';
import { listPeople, problemText } from '@/lib/api';
import { shortDate } from '@/lib/format';
import { count, meetingHref } from '@/lib/peopleMap';
import { beforeMeeting, isDone, lateFirst, promiseKey, type Before, type Promised } from '@/lib/promises';
import type { Person } from '@/lib/types';
import { Torn } from './Paper';
import { PaperScrap } from './PaperScrap';
import { useNewMeeting } from './MeetingActions';
import { PromiseList, useDone } from './PromiseList';

/** How many people are offered before anything is typed */
const OFFERED = 10;
/** The core reads no more than this many */
const MOST = 8;

const together = (names: string[]) => (names.length < 2 ? (names[0] ?? '') : `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`);

export function BeforeYouMeet({ chosen, onChoose }: { chosen: string[]; onChoose: (ids: string[]) => void }) {
  const [people, setPeople] = useState<Person[] | null>(null);
  const [query, setQuery] = useState('');
  const [before, setBefore] = useState<Before | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const { done, mark, problem: tickProblem } = useDone();
  const { make, busy } = useNewMeeting();
  // Ticked here stays in sight until the page is left, so a slip can be taken back
  const [ticked, setTicked] = useState<Set<string>>(new Set());

  useEffect(() => {
    listPeople()
      .then((p) => setPeople(p.filter((one) => !one.is_me)))
      .catch((e) => setProblem(problemText(e)));
  }, []);

  const asked = chosen.join(',');
  useEffect(() => {
    if (!asked) {
      setBefore(null);
      return;
    }
    let live = true;
    beforeMeeting(asked.split(','))
      .then((b) => {
        if (!live) return;
        setBefore(b);
        setProblem(null);
      })
      .catch((e) => live && setProblem(problemText(e)));
    return () => {
      live = false;
    };
  }, [asked]);

  const offered = useMemo(() => {
    const words = query.trim().toLowerCase();
    const recent = [...(people ?? [])].sort((a, b) => (b.last_met ?? '').localeCompare(a.last_met ?? '') || a.name.localeCompare(b.name));
    const picked = recent.filter((p) => chosen.includes(p.id));
    const rest = recent.filter((p) => !chosen.includes(p.id) && (!words || p.name.toLowerCase().includes(words)));
    return [...picked, ...rest.slice(0, OFFERED)];
  }, [people, query, chosen]);

  const open = (list: Promised[]) => lateFirst(list).filter((p) => !isDone(p, done) || ticked.has(promiseKey(p)));
  const tick = (p: Promised, yes: boolean) => {
    if (yes) setTicked((t) => new Set(t).add(promiseKey(p)));
    mark(p, yes);
  };

  const who = before ? together(before.people.map((p) => p.name)) : '';
  const several = (before?.people.length ?? 0) > 1;
  const theirs = before ? open(before.theirs) : [];
  const yours = before ? open(before.yours) : [];
  const last = before?.earlier[0];

  return (
    <section aria-label="Before you meet" className="before">
      <p className="lede">Who are you about to meet? See where you left off. It is read from your notes and summaries on this computer.</p>
      {people?.length === 0 ? (
        <div className="nothing-yet">
          <PaperScrap seed={4} />
          <p>Nobody is here yet. Open a meeting and say who was there.</p>
        </div>
      ) : (
        people && (
          <div className="before-who">
            {people.length > OFFERED && <input type="search" className="person-search" aria-label="Find a person" placeholder="Find a person" value={query} onChange={(e) => setQuery(e.target.value)} />}
            <div className="before-people" role="group" aria-label="Who you are meeting">
              {offered.map((p) => {
                const on = chosen.includes(p.id);
                return (
                  <button
                    key={p.id}
                    type="button"
                    className="before-person"
                    aria-pressed={on}
                    disabled={!on && chosen.length >= MOST}
                    onClick={() => onChoose(on ? chosen.filter((id) => id !== p.id) : [...chosen, p.id])}
                  >
                    {p.name}
                  </button>
                );
              })}
            </div>
          </div>
        )
      )}
      {(problem ?? tickProblem) && (
        <p className="problem" role="alert">
          {problem ?? tickProblem}
        </p>
      )}
      {before && before.people.length > 0 && (
        <Torn tone="sheet" seed={6} label={`Before you meet ${who}`}>
          <div className="before-head">
            <h2 className="section-title">Before you meet {who}</h2>
            <button type="button" className="text-link" disabled={busy} onClick={() => void make(null, before.people.map((p) => p.name))}>
              Start the meeting
            </button>
          </div>
          <p className="model-note">
            {last
              ? `${count(before.times, 'meeting')} together. The last was ${last.meeting.created_at ? shortDate(last.meeting.created_at) : 'on a day that is not known'}.`
              : several
                ? 'No meeting yet with all of them.'
                : 'No meeting together yet.'}
          </p>
          <div className="before-sides">
            <div>
              <h3 className="part-title">{several ? 'They promised' : `${who} promised`}</h3>
              {theirs.length > 0 ? <PromiseList promises={theirs} done={done} onMark={tick} label="What they promised" owners={several} /> : <p className="model-note">Nothing open.</p>}
            </div>
            <div>
              <h3 className="part-title">You promised</h3>
              {!before.me && yours.length === 0 ? (
                <p className="model-note">
                  Mark yourself with “This is me” on <Link href="/people/">your page in People</Link> to see your side.
                </p>
              ) : yours.length > 0 ? (
                <PromiseList promises={yours} done={done} onMark={tick} label="What you promised" />
              ) : (
                <p className="model-note">Nothing open.</p>
              )}
            </div>
          </div>
          {before.earlier.some((e) => e.decisions.length > 0) && (
            <div className="before-decided">
              <h3 className="part-title">What was decided</h3>
              {before.earlier
                .filter((e) => e.decisions.length > 0)
                .map((e) => (
                  <div key={e.meeting.id}>
                    <p>
                      <Link href={meetingHref(e.meeting.id)}>{e.meeting.title}</Link>
                      {e.meeting.created_at && <span className="model-note"> {shortDate(e.meeting.created_at)}</span>}
                    </p>
                    <ul>
                      {e.decisions.map((d, i) => (
                        <li key={i}>{d}</li>
                      ))}
                    </ul>
                  </div>
                ))}
            </div>
          )}
          {!!last?.notes?.length && (
            <div className="before-decided">
              <h3 className="part-title">From your notes last time</h3>
              <ul>
                {last.notes.map((n, i) => (
                  <li key={i}>{n}</li>
                ))}
              </ul>
            </div>
          )}
          {before.topics.length > 0 && (
            <p className="before-topics">
              <span className="part-title">You talk about</span> {before.topics.map((t) => t.topic).join(', ')}
            </p>
          )}
        </Torn>
      )}
    </section>
  );
}

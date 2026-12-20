'use client';

// People: everyone named as a speaker, as the earlier app keeps them. Search by name, sort by
// name, most recent or most meetings; open someone to see the meetings they spoke in. Names are
// given on a meeting's page (click a speaker in "Who spoke when"). A plain first version: the
// person's page, merging and the map come later.

import { useEffect, useMemo, useState } from 'react';
import Link from 'next/link';
import { listPeople, personMeetings } from '@/lib/api';
import { shortDate } from '@/lib/format';
import type { Person, PersonMeeting } from '@/lib/types';

type Sort = 'name' | 'recent' | 'most';

export default function People() {
  const [people, setPeople] = useState<Person[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [query, setQuery] = useState('');
  const [sort, setSort] = useState<Sort>('name');
  const [open, setOpen] = useState<string | null>(null);
  const [meetings, setMeetings] = useState<Record<string, PersonMeeting[]>>({});

  useEffect(() => {
    listPeople()
      .then(setPeople)
      .catch((e) => setProblem(String(e)));
  }, []);

  const shown = useMemo(() => {
    const q = query.trim().toLowerCase();
    const list = (people ?? []).filter((p) => !q || p.name.toLowerCase().includes(q));
    const byName = (a: Person, b: Person) => a.name.localeCompare(b.name, undefined, { sensitivity: 'base' });
    if (sort === 'recent') return [...list].sort((a, b) => (b.last_met ?? '').localeCompare(a.last_met ?? '') || byName(a, b));
    if (sort === 'most') return [...list].sort((a, b) => b.meetings - a.meetings || byName(a, b));
    return [...list].sort(byName);
  }, [people, query, sort]);

  const toggle = (p: Person) => {
    setOpen(open === p.id ? null : p.id);
    if (!meetings[p.id]) {
      personMeetings(p.id)
        .then((m) => setMeetings((all) => ({ ...all, [p.id]: m })))
        .catch((e) => setProblem(String(e)));
    }
  };

  return (
    <div className="models people">
      <h1>People</h1>
      <p className="lede">Everyone named as a speaker. To name someone, open a meeting and click a speaker in “Who spoke when”.</p>
      {problem && (
        <p className="problem" role="alert">
          {problem}
        </p>
      )}
      <div className="people-tools">
        <input aria-label="Search people" placeholder="Search by name" value={query} onChange={(e) => setQuery(e.target.value)} />
        <label>
          Sort by{' '}
          <select value={sort} onChange={(e) => setSort(e.target.value as Sort)}>
            <option value="name">Name</option>
            <option value="recent">Most recent</option>
            <option value="most">Most meetings</option>
          </select>
        </label>
      </div>
      {people && shown.length === 0 && <p className="empty">{people.length === 0 ? 'Nobody has been named yet.' : 'Nobody by that name.'}</p>}
      <ul className="model-list" aria-label="People">
        {shown.map((p) => (
          <li key={p.id} style={{ display: 'contents' }}>
            <button type="button" className="model person-row" aria-expanded={open === p.id} onClick={() => toggle(p)}>
              <span className="model-text">
                <span className="model-name">
                  {p.name}
                  {p.is_me && <span className="model-note"> (you)</span>}
                </span>
                <span className="model-note">
                  {p.meetings === 1 ? '1 meeting' : `${p.meetings} meetings`}
                  {p.last_met && ` · last ${shortDate(p.last_met)}`}
                </span>
              </span>
            </button>
            {open === p.id && (
              <ul className="person-meetings" aria-label={`Meetings with ${p.name}`}>
                {(meetings[p.id] ?? []).map((m) => (
                  <li key={m.id}>
                    <Link href={`/meeting/?id=${encodeURIComponent(m.id)}`}>{m.title}</Link>
                    {m.created_at && <span className="model-note"> {shortDate(m.created_at)}</span>}
                  </li>
                ))}
                {meetings[p.id]?.length === 0 && <li className="model-note">No meetings yet.</li>}
              </ul>
            )}
          </li>
        ))}
      </ul>
    </div>
  );
}

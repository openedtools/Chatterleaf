'use client';

// People: everyone named as a speaker, as the earlier app keeps them. Search by name, sort by
// name, most recent or most meetings; open someone to see the meetings they spoke in. Names are
// given on a meeting's page (click a speaker in "Who spoke when"). AE5b: grouped by the folder
// they appear in most, and opened to the person's panel (what they said, notes, This is me,
// Same person as).

import { useEffect, useMemo, useState } from 'react';
import Link from 'next/link';
import { listPeople } from '@/lib/api';
import { shortDate } from '@/lib/format';
import { peopleFolders } from '@/lib/speakers';
import type { Person } from '@/lib/types';
import { PersonPanel } from '@/components/PersonPanel';
import { useLibrary } from '@/components/Library';

type Sort = 'name' | 'recent' | 'most';

export default function People() {
  const [people, setPeople] = useState<Person[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [query, setQuery] = useState('');
  const [sort, setSort] = useState<Sort>('name');
  const [open, setOpen] = useState<string | null>(null);
  // AE5b: grouped by the folder each person appears in most
  const [grouped, setGrouped] = useState(false);
  const [folderOf, setFolderOf] = useState<Map<string, string | null>>(new Map());
  const { listing } = useLibrary();

  const load = () => {
    listPeople()
      .then(setPeople)
      .catch((e) => setProblem(String(e)));
    peopleFolders()
      .then((all) => setFolderOf(new Map(all.map((f) => [f.person_id, f.folder_id]))))
      .catch(() => setFolderOf(new Map()));
  };
  useEffect(load, []);

  const shown = useMemo(() => {
    const q = query.trim().toLowerCase();
    const list = (people ?? []).filter((p) => !q || p.name.toLowerCase().includes(q));
    const byName = (a: Person, b: Person) => a.name.localeCompare(b.name, undefined, { sensitivity: 'base' });
    if (sort === 'recent') return [...list].sort((a, b) => (b.last_met ?? '').localeCompare(a.last_met ?? '') || byName(a, b));
    if (sort === 'most') return [...list].sort((a, b) => b.meetings - a.meetings || byName(a, b));
    return [...list].sort(byName);
  }, [people, query, sort]);

  const toggle = (p: Person) => setOpen(open === p.id ? null : p.id);

  // Folders by name, then people in no folder
  const groups = useMemo(() => {
    if (!grouped) return [{ key: 'all', name: null as string | null, people: shown }];
    const folders = [...(listing?.folders ?? [])].sort((a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: 'base' }));
    const out = folders.map((f) => ({ key: f.id, name: f.name as string | null, people: shown.filter((p) => folderOf.get(p.id) === f.id) }));
    const known = new Set(folders.map((f) => f.id));
    out.push({ key: 'none', name: 'In no folder', people: shown.filter((p) => !known.has(folderOf.get(p.id) ?? '')) });
    return out.filter((g) => g.people.length > 0);
  }, [grouped, shown, listing, folderOf]);

  const row = (p: Person) => (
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
        <PersonPanel
          key={`${p.id}-${p.is_me}`}
          person={p}
          others={(people ?? []).filter((o) => o.id !== p.id)}
          onChanged={() => {
            load();
          }}
        />
      )}
    </li>
  );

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
        <label>
          <input type="checkbox" checked={grouped} onChange={(e) => setGrouped(e.target.checked)} /> Group by folder
        </label>
      </div>
      {people && shown.length === 0 && <p className="empty">{people.length === 0 ? 'Nobody has been named yet.' : 'Nobody by that name.'}</p>}
      {groups.map((g) => (
        <section key={g.key} className="people-group" aria-label={g.name ?? undefined}>
          {g.name && <h2 className="section-title">{g.name}</h2>}
          <ul className="model-list" aria-label={g.name ? `People in ${g.name}` : 'People'}>
            {g.people.map(row)}
          </ul>
        </section>
      ))}
    </div>
  );
}

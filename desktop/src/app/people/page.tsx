'use client';

// People: everyone named as a speaker, as the earlier app keeps them. Search by name, sort by
// name, most recent or most meetings; open someone to see the meetings they spoke in. Names are
// given on a meeting's page (click a speaker in "Who spoke when"). AE5b: grouped by the folder
// they appear in most, and opened to the person's panel (what they said, notes, This is me,
// Same person as). Parity: the same people as a map, as a table of who meets with whom, and by
// topic (?view=map, table or topics); ?id= opens a person, so every link to one leads here.

import { Suspense, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import Link from 'next/link';
import { useSearchParams } from 'next/navigation';
import { listPeople } from '@/lib/api';
import { shortDate } from '@/lib/format';
import { peopleFolders } from '@/lib/speakers';
import type { Person } from '@/lib/types';
import { EVERYTHING, personHref, type Filters } from '@/lib/peopleMap';
import { PersonPanel } from '@/components/PersonPanel';
import { MapFilters, PeopleMapView, usePeopleMap } from '@/components/PeopleMapView';
import { PaperScrap } from '@/components/PaperScrap';
import { TopicsView } from '@/components/TopicsView';
import { useLibrary } from '@/components/Library';

type Sort = 'name' | 'recent' | 'most';

const VIEWS = [
  { id: 'list', name: 'List', href: '/people/' },
  { id: 'map', name: 'Map', href: '/people/?view=map' },
  { id: 'table', name: 'Table', href: '/people/?view=table' },
  { id: 'topics', name: 'Topics', href: '/people/?view=topics' },
];

export default function PeoplePage() {
  return (
    <Suspense fallback={null}>
      <People />
    </Suspense>
  );
}

function People() {
  const params = useSearchParams();
  const view = VIEWS.find((v) => v.id === params.get('view'))?.id ?? 'list';
  // The address holds who is open, so links on this page to another person work every time
  const open = params.get('id');
  const setOpen = useCallback((id: string | null) => window.history.replaceState(null, '', id ? personHref(id) : '/people/'), []);
  // The map, the table and the topics share one choice of meetings
  const [filters, setFilters] = useState<Filters>(EVERYTHING);
  const drawn = view === 'map' || view === 'table';
  const { map, problem: mapProblem } = usePeopleMap(filters, drawn);
  const [said, setSaid] = useState<string | null>(null);
  const [people, setPeople] = useState<Person[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [query, setQuery] = useState('');
  const [sort, setSort] = useState<Sort>('name');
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

  // Opened by a link, a person's row takes the focus; pressed here, it has it already
  const pressed = useRef(false);
  const toggle = (p: Person) => {
    pressed.current = true;
    setSaid(null);
    setOpen(open === p.id ? null : p.id);
  };
  const rowOf = useRef(new Map<string, HTMLButtonElement>());
  const search = useRef<HTMLInputElement>(null);
  const loaded = people !== null;
  useEffect(() => {
    if (open && loaded && !pressed.current) {
      const row = rowOf.current.get(open);
      row?.focus({ preventScroll: true });
      row?.scrollIntoView({ block: 'start' });
    }
    pressed.current = false;
  }, [open, loaded]);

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
      <button type="button" className="model person-row" aria-expanded={open === p.id} onClick={() => toggle(p)} ref={(el) => void (el ? rowOf.current.set(p.id, el) : rowOf.current.delete(p.id))}>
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
          onRemoved={(words) => {
            setSaid(words);
            setOpen(null);
            load();
            search.current?.focus();
          }}
        />
      )}
    </li>
  );

  return (
    <div className="models people" data-view={view}>
      <h1>People</h1>
      <nav className="people-views" aria-label="Ways to see people">
        {VIEWS.map((v) => (
          <Link key={v.id} href={v.href} aria-current={v.id === view ? 'page' : undefined}>
            {v.name}
          </Link>
        ))}
      </nav>
      {view === 'list' ? (
        <>
          <p className="lede">Everyone you have met. In a meeting, add who was there under its title, or click a speaker in “Who spoke when”.</p>
          {problem && (
            <p className="problem" role="alert">
              {problem}
            </p>
          )}
          <div className="people-tools">
            <input ref={search} aria-label="Search people" placeholder="Search by name" value={query} onChange={(e) => setQuery(e.target.value)} />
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
          <p className="model-note" role="status">
            {said}
          </p>
          {people?.length === 0 && (
            <div className="nothing-yet">
              <PaperScrap />
              <p className="empty">Nobody has been named yet.</p>
            </div>
          )}
          {people && people.length > 0 && shown.length === 0 && <p className="empty">Nobody by that name.</p>}
          {people && shown.length > 0 && groups.map((g) => (
            <section key={g.key} className="people-group" aria-label={g.name ?? undefined}>
              {g.name && <h2 className="section-title">{g.name}</h2>}
              <ul className="model-list" aria-label={g.name ? `People in ${g.name}` : 'People'}>
                {g.people.map(row)}
              </ul>
            </section>
          ))}
        </>
      ) : (
        <>
          <MapFilters filters={filters} onChange={setFilters} me={map?.me?.name ?? null} topics={view === 'topics'} />
          {drawn ? <PeopleMapView map={map} problem={mapProblem} filters={filters} table={view === 'table'} /> : <TopicsView filters={filters} first={params.get('topic')} />}
        </>
      )}
    </div>
  );
}

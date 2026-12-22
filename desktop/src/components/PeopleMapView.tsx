'use client';

// People, Map and Table (parity): who meets with whom, for the meetings the filters choose. The
// map draws people as scraps of coloured paper and their meetings as lines; the table lists the
// same lines in words. Everything on the map is reached with Tab, people first, and says what it
// is. The filters are kept while going between Map, Table and Topics.

import { useEffect, useMemo, useRef, useState } from 'react';
import Link from 'next/link';
import { useRouter } from 'next/navigation';
import { shortDate } from '@/lib/format';
import { problemText } from '@/lib/api';
import {
  arrange, count, lineLabel, linePath, lineWidth, mapHeight, mapNotes, meetingHref, NO_FOLDER, peopleMap, personHref, personLabel, tornCircle, whichOf,
  type Filters, type MapLine, type Met, type PeopleMap,
} from '@/lib/peopleMap';
import { leafColour, useLibrary } from './Library';
import { LeafMark } from './Paper';
import { PaperScrap } from './PaperScrap';

/** How long the filters rest before the map is asked for again */
const SETTLE_MS = 250;
const LEASTS = [1, 2, 3, 5, 10];

type Kind = 'together' | 'mentioned';
type Chosen = { key: string; label: string; meetings: Met[] };

export function MapFilters({ filters, onChange, me, topics }: { filters: Filters; onChange: (f: Filters) => void; me: string | null; topics: boolean }) {
  const { listing } = useLibrary();
  const set = (some: Partial<Filters>) => onChange({ ...filters, ...some });
  const backwards = filters.from && filters.to && filters.from > filters.to;
  return (
    <div className="map-filters" role="group" aria-label="Which meetings">
      <label>
        From <input type="date" value={filters.from} max="9999-12-31" onChange={(e) => set({ from: e.target.value })} />
      </label>
      <label>
        To <input type="date" value={filters.to} max="9999-12-31" onChange={(e) => set({ to: e.target.value })} />
      </label>
      <label>
        Folder{' '}
        <select value={filters.folder} onChange={(e) => set({ folder: e.target.value })}>
          <option value="">All meetings</option>
          {listing?.folders.map((f) => (
            <option key={f.id} value={f.id}>
              {f.name}
            </option>
          ))}
          <option value={NO_FOLDER}>In no folder</option>
        </select>
      </label>
      {!topics && (
        <>
          <label>
            Together at least{' '}
            <select value={filters.atLeast} onChange={(e) => set({ atLeast: Number(e.target.value) })}>
              {LEASTS.map((n) => (
                <option key={n} value={n}>
                  {n === 1 ? 'once' : `${n} times`}
                </option>
              ))}
            </select>
          </label>
          <label>
            <input type="checkbox" checked={filters.mentions} onChange={(e) => set({ mentions: e.target.checked })} /> Show mentions
          </label>
          {me && (
            <label>
              <input type="checkbox" checked={filters.hideMe} onChange={(e) => set({ hideMe: e.target.checked })} /> Hide me ({me})
            </label>
          )}
        </>
      )}
      {backwards && <p className="model-note" role="status">The first day is after the last, so no meeting fits.</p>}
    </div>
  );
}

/** The map's answer for the filters; an answer to older filters is dropped */
export function usePeopleMap(filters: Filters, wanted: boolean) {
  const [map, setMap] = useState<PeopleMap | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const asked = useRef(false);
  useEffect(() => {
    if (!wanted) return;
    let live = true;
    const ask = () =>
      peopleMap({ ...whichOf(filters), at_least: filters.atLeast, mentions: filters.mentions, hide_me: filters.hideMe })
        .then((m) => {
          if (!live) return;
          setMap(m);
          setProblem(null);
        })
        .catch((e) => live && setProblem(problemText(e)));
    const t = window.setTimeout(() => void ask(), asked.current ? SETTLE_MS : 0);
    asked.current = true;
    return () => {
      live = false;
      window.clearTimeout(t);
    };
  }, [filters, wanted]);
  return { map, problem };
}

function MeetingList({ chosen, onClose }: { chosen: Chosen; onClose: () => void }) {
  return (
    <section className="map-chosen" aria-label={chosen.label}>
      <h2 className="part-title">{chosen.label}</h2>
      <Meetings meetings={chosen.meetings} />
      <button type="button" className="quiet-button" onClick={onClose}>
        Close
      </button>
    </section>
  );
}

export function Meetings({ meetings, label }: { meetings: Met[]; label?: string }) {
  return (
    <ul className="link-list" aria-label={label}>
      {meetings.map((m) => (
        <li key={m.id}>
          <Link href={meetingHref(m.id)}>{m.title.trim() || 'New meeting'}</Link>
          {m.created_at && <span className="model-note"> {shortDate(m.created_at)}</span>}
        </li>
      ))}
    </ul>
  );
}

function Drawing({ map, chosen, onChoose }: { map: PeopleMap; chosen: Chosen | null; onChoose: (c: Chosen | null) => void }) {
  const { listing } = useLibrary();
  const router = useRouter();
  const box = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  /** The person or line under the pointer or the focus */
  const [near, setNear] = useState<string | null>(null);
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const measure = () => setWidth(Math.max(Math.floor(el.clientWidth), 320));
    measure();
    const watch = new ResizeObserver(measure);
    watch.observe(el);
    return () => watch.disconnect();
  }, []);

  const height = mapHeight(map.people.length, width || 700);
  const spots = useMemo(() => (width ? arrange(map.people, map.lines, width, height) : []), [map, width, height]);
  const at = useMemo(() => new Map(spots.map((s) => [s.id, s])), [spots]);
  const names = useMemo(() => new Map(map.people.map((p) => [p.id, p.name])), [map]);
  const leaf = (folder: string | null) => leafColour(listing?.folders.find((f) => f.id === folder)?.leaf);
  const mostOf = map.people.map((p) => p.folder_id);
  const key = (listing?.folders ?? []).filter((f) => mostOf.includes(f.id));

  const lines = map.lines.flatMap((l: MapLine) =>
    (['together', 'mentioned'] as Kind[])
      .filter((kind) => l[kind].length > 0)
      .map((kind) => ({ key: `${kind}:${l.a}:${l.b}`, kind, a: l.a, b: l.b, both: l.together.length > 0, meetings: l[kind], label: lineLabel(kind, names.get(l.a) ?? '', names.get(l.b) ?? '', l[kind].length) })),
  );
  const nearLine = lines.find((l) => l.key === near);
  /** Lit when it is, or touches, what is under the pointer; everything is when nothing is */
  const litLine = (l: (typeof lines)[number]) => !near || l.key === near || l.a === near || l.b === near;
  const litPerson = (id: string) =>
    !near || id === near || (nearLine ? nearLine.a === id || nearLine.b === id : lines.some((l) => (l.a === near && l.b === id) || (l.b === near && l.a === id)));
  const over = (id: string) => ({
    onPointerEnter: () => setNear(id),
    onPointerLeave: () => setNear(null),
    onFocus: () => setNear(id),
    onBlur: () => setNear(null),
  });
  const pressed = (act: () => void) => (e: React.KeyboardEvent) => {
    if (e.key !== 'Enter' && e.key !== ' ') return;
    e.preventDefault();
    act();
  };
  const short = (name: string) => (Array.from(name).length > 14 ? `${Array.from(name).slice(0, 13).join('').trimEnd()}\u2026` : name);

  return (
    <>
      <div ref={box} className="map-paper" style={{ height }}>
        <div className="grain" aria-hidden="true" />
        {spots.length > 0 && (
          <>
            {/* People come first for the keyboard, and are drawn above the lines */}
            <svg className="map-people" width={width} height={height} role="group" aria-label="People on the map">
              {map.people.map((p, i) => {
                const s = at.get(p.id);
                if (!s) return null;
                const open = () => router.push(personHref(p.id));
                return (
                  <g key={p.id} role="link" tabIndex={0} aria-label={personLabel(p)} className="map-person" data-lit={litPerson(p.id)} transform={`translate(${s.x.toFixed(1)} ${s.y.toFixed(1)})`} onClick={open} onKeyDown={pressed(open)} {...over(p.id)}>
                    <title>{personLabel(p)}</title>
                    <circle className="map-ring" r={s.r + 4.5} />
                    <g className="map-scrap">
                      <path d={tornCircle(s.r + 1.6, i + 5, 1.5)} className="map-core" />
                      <path d={tornCircle(s.r, i)} style={{ fill: leaf(p.folder_id) }} />
                    </g>
                    <text y={s.r + 15}>{short(p.name)}</text>
                  </g>
                );
              })}
            </svg>
            <svg className="map-lines" width={width} height={height} role="group" aria-label="Lines between people" data-many={lines.length > 150 || undefined}>
              {lines.map((l) => {
                const [a, b] = [at.get(l.a), at.get(l.b)];
                if (!a || !b) return null;
                // A mention beside meetings together bows aside, so both can be seen
                const d = linePath(a, b, l.kind === 'mentioned' && l.both ? 26 : 0);
                const on = chosen?.key === l.key;
                const choose = () => onChoose(on ? null : { key: l.key, label: l.label, meetings: l.meetings });
                return (
                  <g key={l.key} role="button" tabIndex={0} aria-label={l.label} aria-pressed={on} className={`map-line map-line-${l.kind}`} data-lit={litLine(l)} data-near={near === l.key || on || undefined} onClick={choose} onKeyDown={pressed(choose)} {...over(l.key)}>
                    <title>{l.label}</title>
                    <path className="map-reach" d={d} />
                    <path className="map-stroke" d={d} style={{ strokeWidth: l.kind === 'together' ? lineWidth(l.meetings.length) : 1.6 }} />
                  </g>
                );
              })}
            </svg>
          </>
        )}
      </div>
      <p className="map-key">
        {key.map((f) => (
          <span key={f.id}>
            <LeafMark size={12} colour={leafColour(f.leaf)} vein={false} /> {f.name}
          </span>
        ))}
        {map.people.some((p) => !key.some((f) => f.id === p.folder_id)) && (
          <span>
            <LeafMark size={12} colour={leafColour(null)} vein={false} /> In no folder
          </span>
        )}
        <span>
          <svg width="22" height="8" aria-hidden="true">
            <path d="M1 4h20" className="map-key-together" />
          </svg>{' '}
          Met together
        </span>
        {lines.some((l) => l.kind === 'mentioned') && (
          <span>
            <svg width="22" height="8" aria-hidden="true">
              <path d="M1 4h20" className="map-key-mentioned" />
            </svg>{' '}
            One mentioned the other
          </span>
        )}
      </p>
    </>
  );
}

function Table({ map }: { map: PeopleMap }) {
  const [open, setOpen] = useState<string | null>(null);
  const names = new Map(map.people.map((p) => [p.id, p.name]));
  const rows = [...map.lines].sort((x, y) => y.together.length - x.together.length || y.mentioned.length - x.mentioned.length || (names.get(x.a) ?? '').localeCompare(names.get(y.a) ?? ''));
  const alone = map.people.filter((p) => !map.lines.some((l) => l.a === p.id || l.b === p.id));
  const cell = (l: MapLine, kind: Kind) => {
    const n = l[kind].length;
    if (!n) return <span className="model-note">none</span>;
    const id = `${kind}:${l.a}:${l.b}`;
    return (
      <button type="button" className="quiet-button" aria-expanded={open === id} aria-label={lineLabel(kind, names.get(l.a) ?? '', names.get(l.b) ?? '', n)} onClick={() => setOpen(open === id ? null : id)}>
        {n}
      </button>
    );
  };
  return (
    <>
      <table className="map-table">
        <caption className="visually-hidden">Who meets with whom</caption>
        <thead>
          <tr>
            <th scope="col">Two people</th>
            <th scope="col">Meetings together</th>
            <th scope="col">Mentions</th>
          </tr>
        </thead>
        {rows.map((l) => {
          const kind = (['together', 'mentioned'] as Kind[]).find((k) => open === `${k}:${l.a}:${l.b}`);
          return (
            <tbody key={`${l.a}:${l.b}`}>
              <tr>
                <th scope="row">
                  <Link href={personHref(l.a)}>{names.get(l.a)}</Link> and <Link href={personHref(l.b)}>{names.get(l.b)}</Link>
                </th>
                <td>{cell(l, 'together')}</td>
                <td>{cell(l, 'mentioned')}</td>
              </tr>
              {kind && (
                <tr>
                  <td colSpan={3}>
                    <Meetings meetings={l[kind]} label={lineLabel(kind, names.get(l.a) ?? '', names.get(l.b) ?? '', l[kind].length)} />
                  </td>
                </tr>
              )}
            </tbody>
          );
        })}
      </table>
      {alone.length > 0 && (
        <p className="map-notes">
          With no one else in these meetings:{' '}
          {alone.map((p, i) => (
            <span key={p.id}>
              {i > 0 && ', '}
              <Link href={personHref(p.id)}>{p.name}</Link>
            </span>
          ))}
        </p>
      )}
    </>
  );
}

export function PeopleMapView({ map, problem, filters, table }: { map: PeopleMap | null; problem: string | null; filters: Filters; table: boolean }) {
  const [chosen, setChosen] = useState<Chosen | null>(null);
  // What was chosen may not be on the next map
  useEffect(() => setChosen(null), [map]);
  if (problem)
    return (
      <p className="problem" role="alert">
        {problem}
      </p>
    );
  if (!map) return null;
  const empty = map.people.length === 0;
  const notes = mapNotes(map, filters.atLeast);
  return (
    <>
      <p className="visually-hidden" role="status">
        {empty ? 'No one to show.' : `${count(map.people.length, 'person', 'people')} and ${count(map.lines.length, 'link')} from ${count(map.meetings, 'meeting')}.`}
      </p>
      {empty ? (
        <div className="nothing-yet">
          <PaperScrap />
          <p>{map.apart > 0 ? 'No two people met that often in these meetings.' : map.meetings === 0 ? 'No meetings fit.' : 'Nobody is named in these meetings yet.'}</p>
        </div>
      ) : table ? (
        <Table map={map} />
      ) : (
        <Drawing map={map} chosen={chosen} onChoose={setChosen} />
      )}
      {chosen && !table && <MeetingList chosen={chosen} onClose={() => setChosen(null)} />}
      {notes.length > 0 && (
        <ul className="map-notes">
          {notes.map((n) => (
            <li key={n}>{n}</li>
          ))}
        </ul>
      )}
    </>
  );
}

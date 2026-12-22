'use client';

// A person, opened on the People page (plan AE5b): the meetings they spoke in, what they said,
// notes about them, "This is me", "Same person as" someone else (a merge), and forgetting the
// voice remembered for them. People from another device are only read here. Parity: a new name,
// removing them, a search of everything they said, and who and what they are linked with.

import { useEffect, useRef, useState, type FormEvent } from 'react';
import Link from 'next/link';
import { personMeetings, problemText } from '@/lib/api';
import { clock, shortDate } from '@/lib/format';
import { forgetVoice, mergePeople, personPage, setMe, setPersonNotes, type PersonLine, type PersonPage } from '@/lib/speakers';
import type { Person, PersonMeeting } from '@/lib/types';
import { longEnough } from '@/lib/keys';
import { count, meetingHref, personHref, personLinks, personSaid, removePerson, renamePerson, type PersonLinks } from '@/lib/peopleMap';
import { findFolded, Marked } from './SidebarSearch';

/** Lines under the meetings they were said in */
function inMeetings(lines: PersonLine[]) {
  const groups: { id: string; title: string; at: string | null; lines: PersonLine[] }[] = [];
  for (const l of lines) {
    const last = groups[groups.length - 1];
    if (last?.id === l.meeting_id) last.lines.push(l);
    else groups.push({ id: l.meeting_id, title: l.meeting_title, at: l.meeting_created_at, lines: [l] });
  }
  return groups;
}

function Lines({ lines, words = '' }: { lines: PersonLine[]; words?: string }) {
  return (
    <>
      {inMeetings(lines).map((g) => (
        <div key={g.id} className="person-said-meeting">
          <h3>
            <Link href={meetingHref(g.id)}>{g.title}</Link>
            {g.at && <span className="model-note"> {shortDate(g.at)}</span>}
          </h3>
          {g.lines.map((l) => (
            <p key={l.line_id}>
              <Link className="line-time" href={meetingHref(g.id, l.start)} aria-label={`At ${clock(l.start)} in ${g.title}`}>
                {clock(l.start)}
              </Link>{' '}
              <Marked text={l.text} at={words ? findFolded(l.text, words) : -1} len={Array.from(words).length} />
            </p>
          ))}
        </div>
      ))}
    </>
  );
}

/** Everything they said, in every meeting, searched by its words (parity, Search what they said) */
function Said({ person, latest }: { person: Person; latest: PersonLine[] }) {
  const [query, setQuery] = useState('');
  const [found, setFound] = useState<{ words: string; lines: PersonLine[]; total: number } | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const words = query.trim();
  const asking = longEnough(words);
  useEffect(() => {
    if (!asking) {
      setFound(null);
      setProblem(null);
      return;
    }
    let live = true;
    const t = window.setTimeout(() => {
      personSaid(person.id, words)
        .then((r) => {
          if (!live) return;
          setFound({ words, ...r });
          setProblem(null);
        })
        .catch((e) => live && setProblem(problemText(e)));
    }, 200);
    return () => {
      live = false;
      window.clearTimeout(t);
    };
  }, [person.id, words, asking]);
  return (
    <section className="person-said" aria-label={`What ${person.name} said`}>
      <h2 className="section-title">What they said</h2>
      <input type="search" className="person-search" aria-label={`Search what ${person.name} said`} placeholder="Search all their meetings" value={query} onChange={(e) => setQuery(e.target.value)} />
      <p className="model-note" role="status">
        {!words ? null : !asking ? 'Keep typing' : !found ? (problem ? null : 'Searching\u2026') : found.total === 0 ? `They have not said \u201c${found.words}\u201d.` : found.total > found.lines.length ? `The latest ${found.lines.length} of ${count(found.total, 'line')}` : count(found.total, 'line')}
      </p>
      {problem && (
        <p className="problem" role="alert">
          {problem}
        </p>
      )}
      <Lines lines={asking ? (found?.lines ?? []) : latest} words={asking ? found?.words : ''} />
    </section>
  );
}

/** Who they meet, what they took on, who speaks of them and what about (parity, the person's links) */
function Links({ person }: { person: Person }) {
  const [links, setLinks] = useState<PersonLinks | null>(null);
  useEffect(() => {
    let live = true;
    // An extra: without it the rest of the panel still stands
    personLinks(person.id)
      .then((l) => live && setLinks(l ?? null))
      .catch(() => live && setLinks(null));
    return () => {
      live = false;
    };
  }, [person.id, person.name]);
  if (!links) return null;
  const { meets, committed, mentioned, talks_about: about } = links;
  const more = [
    links.more_mentions > 0 ? count(links.more_mentions, 'other mention') : null,
    links.shared_names > 0 ? `${count(links.shared_names, 'other mention')} could mean someone else of that name` : null,
  ].filter(Boolean);
  return (
    <div className="person-links">
      {meets.length > 0 && (
        <section aria-label="Meets most with">
          <h2 className="part-title">Meets most with</h2>
          <ul className="link-list">
            {meets.map((m) => (
              <li key={m.id}>
                <Link href={personHref(m.id)}>{m.name}</Link> <span className="model-note">{count(m.meetings, 'meeting')} together</span>
              </li>
            ))}
          </ul>
        </section>
      )}
      {about.length > 0 && (
        <section aria-label="Talks about">
          <h2 className="part-title">Talks about</h2>
          <ul className="link-list link-list-inline">
            {about.map((t) => (
              <li key={t.topic}>
                <Link href={`/people/?view=topics&topic=${encodeURIComponent(t.topic)}`} aria-label={`${t.topic}, ${count(t.meetings, 'meeting')}`}>
                  {t.topic} · {t.meetings}
                </Link>
              </li>
            ))}
          </ul>
        </section>
      )}
      {committed.length > 0 && (
        <section aria-label="Committed to">
          <h2 className="part-title">Committed to</h2>
          <ul className="link-list">
            {committed.map((c, i) => (
              <li key={`${c.meeting.id}-${i}`}>
                {c.task}
                {c.due && <span className="model-note"> Due {c.due}</span>}{' '}
                <span className="model-note">
                  {c.at != null && (
                    <Link className="line-time" href={meetingHref(c.meeting.id, c.at)} aria-label={`At ${clock(c.at)} in ${c.meeting.title}`}>
                      {clock(c.at)}
                    </Link>
                  )}{' '}
                  <Link href={meetingHref(c.meeting.id)}>{c.meeting.title}</Link>
                </span>
              </li>
            ))}
          </ul>
        </section>
      )}
      {(mentioned.length > 0 || more.length > 0) && (
        <section aria-label="Mentioned in">
          <h2 className="part-title">Mentioned in</h2>
          <ul className="link-list">
            {mentioned.map((l) => (
              <li key={l.line_id}>
                <Link className="line-time" href={meetingHref(l.meeting_id, l.start)} aria-label={`At ${clock(l.start)} in ${l.meeting_title}`}>
                  {clock(l.start)}
                </Link>{' '}
                {l.text}{' '}
                <span className="model-note">
                  <Link href={meetingHref(l.meeting_id)}>{l.meeting_title}</Link>
                </span>
              </li>
            ))}
          </ul>
          {more.length > 0 && <p className="model-note">{more.join('. ')}.</p>}
        </section>
      )}
    </div>
  );
}

/** A new name, or taking them out of People (parity, A person's page) */
function NameAndRemove({ person, onRenamed, onRemoved }: { person: Person; onRenamed: (name: string) => void; onRemoved: (words: string) => void }) {
  const [mode, setMode] = useState<'show' | 'rename' | 'remove'>('show');
  const [name, setName] = useState(person.name);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const renameButton = useRef<HTMLButtonElement>(null);
  const removeButton = useRef<HTMLButtonElement>(null);
  const question = useRef<HTMLDivElement>(null);
  const back = useRef<'rename' | 'remove' | null>(null);
  useEffect(() => {
    if (mode === 'remove') question.current?.focus();
    if (mode !== 'show' || !back.current) return;
    (back.current === 'rename' ? renameButton : removeButton).current?.focus();
    back.current = null;
  }, [mode]);
  const close = (to: 'rename' | 'remove') => {
    back.current = to;
    setProblem(null);
    setMode('show');
  };
  const work = async (act: () => Promise<void>) => {
    if (busy) return;
    setBusy(true);
    setProblem(null);
    try {
      await act();
    } catch (e) {
      setProblem(problemText(e));
    }
    setBusy(false);
  };
  const rename = (e: FormEvent) => {
    e.preventDefault();
    if (name.trim() === person.name) return close('rename');
    void work(async () => {
      const kept = await renamePerson(person.id, name);
      close('rename');
      onRenamed(kept);
    });
  };
  const escape = (to: 'rename' | 'remove') => (e: React.KeyboardEvent) => {
    if (e.key !== 'Escape') return;
    e.preventDefault();
    close(to);
  };
  const said = problem && (
    <p className="side-problem" role="alert">
      {problem}
    </p>
  );
  if (mode === 'rename')
    return (
      <form className="topic-actions" onSubmit={rename} onKeyDown={escape('rename')}>
        <input autoFocus className="topic-name" aria-label={`New name for ${person.name}`} value={name} maxLength={200} onFocus={(e) => e.target.select()} onChange={(e) => setName(e.target.value)} />
        <button type="submit" className="settings-button" disabled={busy}>
          Rename
        </button>
        <button type="button" className="quiet-button" onClick={() => close('rename')}>
          Cancel
        </button>
        {said}
      </form>
    );
  if (mode === 'remove') {
    const text = `Remove ${person.name} from People? The voice remembered for them is forgotten, and their meetings show no name for them. What was said stays.`;
    return (
      <div ref={question} className="topic-ask" role="group" aria-label={text} tabIndex={-1} onKeyDown={escape('remove')}>
        <p>{text}</p>
        <div className="topic-actions">
          <button
            type="button"
            className="settings-button"
            disabled={busy}
            onClick={() =>
              void work(async () => {
                const n = await removePerson(person.id);
                onRemoved(`Removed ${person.name}${n > 0 ? ` from ${count(n, 'meeting')}` : ''}.`);
              })
            }
          >
            Remove person
          </button>
          <button type="button" className="quiet-button" onClick={() => close('remove')}>
            Keep them
          </button>
        </div>
        {said}
      </div>
    );
  }
  return (
    <div className="topic-actions">
      <button
        ref={renameButton}
        type="button"
        className="quiet-button"
        onClick={() => {
          setName(person.name);
          setMode('rename');
        }}
      >
        Rename
      </button>
      <button ref={removeButton} type="button" className="quiet-button" onClick={() => setMode('remove')}>
        Remove from People
      </button>
    </div>
  );
}

export function PersonPanel({ person, others, onChanged, onRemoved }: { person: Person; others: Person[]; onChanged: () => void; onRemoved: (words: string) => void }) {
  const [meetings, setMeetings] = useState<PersonMeeting[] | null>(null);
  const [page, setPage] = useState<PersonPage | null>(null);
  const [notes, setNotes] = useState('');
  const [forgetting, setForgetting] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [said, setSaid] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    personMeetings(person.id)
      .then((m) => live && setMeetings(m))
      .catch((e) => live && setProblem(String(e)));
    personPage(person.id)
      .then((p) => {
        if (!live) return;
        setPage(p);
        setNotes(p?.notes ?? '');
      })
      .catch((e) => live && setProblem(String(e)));
    return () => {
      live = false;
    };
  }, [person.id]);

  const act = async (work: () => Promise<unknown>, done?: string) => {
    try {
      await work();
      setProblem(null);
      setSaid(done ?? null);
      onChanged();
    } catch (e) {
      setProblem(String(e));
    }
  };

  const locked = page?.elsewhere ?? false;
  return (
    <div className="person-panel" aria-label={`About ${person.name}`} role="group">
      <ul className="person-meetings" aria-label={`Meetings with ${person.name}`}>
        {(meetings ?? []).map((m) => (
          <li key={m.id}>
            <Link href={`/meeting/?id=${encodeURIComponent(m.id)}`}>{m.title}</Link>
            {m.created_at && <span className="model-note"> {shortDate(m.created_at)}</span>}
          </li>
        ))}
        {meetings?.length === 0 && <li className="model-note">No meetings yet.</li>}
      </ul>

      {locked ? (
        <p className="model-note">{person.name} came from another device, so they can only be changed there.</p>
      ) : (
        page && (
          <div className="person-choices">
            <label className="person-notes">
              Notes about {person.name}
              <textarea
                value={notes}
                placeholder="Role, organization, how you know them"
                rows={3}
                maxLength={20000}
                onChange={(e) => setNotes(e.target.value)}
                onBlur={() => notes !== (page.notes ?? '') && void act(() => setPersonNotes(person.id, notes).then(() => setPage({ ...page, notes: notes.trim() ? notes : null })), 'Notes kept.')}
              />
            </label>
            <label className="person-me">
              <input type="checkbox" checked={person.is_me} onChange={(e) => void act(() => setMe(e.target.checked ? person.id : null))} />
              This is me
            </label>
            {others.length > 0 && (
              <label className="speaker-merge">
                Same person as{' '}
                <select value="" onChange={(e) => e.target.value && void act(() => mergePeople(person.id, e.target.value))}>
                  <option value="">Choose someone</option>
                  {others.map((o) => (
                    <option key={o.id} value={o.id}>
                      {o.name}
                    </option>
                  ))}
                </select>
              </label>
            )}
            {page.voice &&
              (forgetting ? (
                <span role="group" aria-label="Forget their voice">
                  Their name and meetings stay; only the voice used for “Sounds like” goes.{' '}
                  <button type="button" className="quiet-button" onClick={() => void act(() => forgetVoice(person.id).then(() => setPage({ ...page, voice: false })), 'Voice forgotten.')}>
                    Forget
                  </button>
                  <button type="button" className="quiet-button" onClick={() => setForgetting(false)}>
                    Keep
                  </button>
                </span>
              ) : (
                <button type="button" className="quiet-button" onClick={() => setForgetting(true)}>
                  Forget their voice
                </button>
              ))}
            <NameAndRemove
              person={person}
              onRenamed={(name) => {
                setSaid(`Now called ${name}.`);
                onChanged();
              }}
              onRemoved={onRemoved}
            />
          </div>
        )
      )}
      {said && <p className="model-note" role="status">{said}</p>}
      {problem && (
        <p className="problem" role="alert">
          {problem}
        </p>
      )}

      <Links person={person} />
      {page && page.lines.length > 0 && <Said person={person} latest={page.lines} />}
    </div>
  );
}

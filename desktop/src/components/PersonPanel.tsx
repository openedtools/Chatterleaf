'use client';

// A person, opened on the People page (plan AE5b): the meetings they spoke in, what they said,
// notes about them, "This is me", "Same person as" someone else (a merge), and forgetting the
// voice remembered for them. People from another device are only read here.

import { useEffect, useMemo, useState } from 'react';
import Link from 'next/link';
import { personMeetings } from '@/lib/api';
import { clock, shortDate } from '@/lib/format';
import { forgetVoice, mergePeople, personPage, setMe, setPersonNotes, type PersonLine, type PersonPage } from '@/lib/speakers';
import type { Person, PersonMeeting } from '@/lib/types';

export function PersonPanel({ person, others, onChanged }: { person: Person; others: Person[]; onChanged: () => void }) {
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

  // What they said, meeting by meeting
  const byMeeting = useMemo(() => {
    const groups: { id: string; title: string; at: string | null; lines: PersonLine[] }[] = [];
    for (const l of page?.lines ?? []) {
      const last = groups[groups.length - 1];
      if (last?.id === l.meeting_id) last.lines.push(l);
      else groups.push({ id: l.meeting_id, title: l.meeting_title, at: l.meeting_created_at, lines: [l] });
    }
    return groups;
  }, [page]);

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
          </div>
        )
      )}
      {said && <p className="model-note" role="status">{said}</p>}
      {problem && (
        <p className="problem" role="alert">
          {problem}
        </p>
      )}

      {byMeeting.length > 0 && (
        <section className="person-said" aria-label={`What ${person.name} said`}>
          <h2 className="section-title">What they said</h2>
          {byMeeting.map((g) => (
            <div key={g.id} className="person-said-meeting">
              <h3>
                <Link href={`/meeting/?id=${encodeURIComponent(g.id)}`}>{g.title}</Link>
                {g.at && <span className="model-note"> {shortDate(g.at)}</span>}
              </h3>
              {g.lines.map((l) => (
                <p key={l.line_id}>
                  <Link className="line-time" href={`/meeting/?id=${encodeURIComponent(g.id)}&t=${Math.floor(l.start)}`} aria-label={`At ${clock(l.start)} in ${g.title}`}>
                    {clock(l.start)}
                  </Link>{' '}
                  {l.text}
                </p>
              ))}
            </div>
          ))}
        </section>
      )}
    </div>
  );
}

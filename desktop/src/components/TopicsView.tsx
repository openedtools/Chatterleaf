'use client';

// People, Topics (parity): what the chosen meetings were about. The model in Settings, Summaries
// names them, only when Find topics is pressed, one meeting at a time, with Stop. A topic opens to
// its meetings and people; it can be renamed (joining another topic of that name) or removed, in
// every meeting that has it, which is said first when it reaches past this page's choice.

import { useCallback, useEffect, useRef, useState, type FormEvent, type RefObject } from 'react';
import Link from 'next/link';
import { listen } from '@tauri-apps/api/event';
import { aiSettings, inApp, problemText } from '@/lib/api';
import {
  count, findTopics, personHref, removeTopic, renameTopic, stopTopics, topicsList, topicsNow, topicUse, TOPICS_EVENT, whichOf,
  type Filters, type Topic, type TopicsEvent, type TopicsView as View, type Which,
} from '@/lib/peopleMap';
import type { AiView } from '@/lib/types';
import { Meetings } from './PeopleMapView';
import { PaperScrap } from './PaperScrap';

const SETTLE_MS = 250;

const outsideWords = (n: number) => (n > 0 ? `, including ${count(n, 'meeting')} outside these filters` : '');
const same = (a: string, b: string) => a.trim().replace(/\s+/g, ' ').toLowerCase() === b.toLowerCase();

/** A question under the control that asked it. The focus goes to the question, not to a button,
 *  so the Enter that opened it cannot answer it; Escape is No. */
function Ask({ text, yes, no, onYes, onNo, busy, problem }: { text: string; yes: string; no: string; onYes: () => void; onNo: () => void; busy: boolean; problem: string | null }) {
  const self = useRef<HTMLDivElement>(null);
  useEffect(() => self.current?.focus(), []);
  return (
    <div
      ref={self}
      className="topic-ask"
      role="group"
      aria-label={text}
      tabIndex={-1}
      onKeyDown={(e) => {
        if (e.key === 'Escape') {
          e.preventDefault();
          onNo();
        }
      }}
    >
      <p>{text}</p>
      <div className="topic-actions">
        <button type="button" className="settings-button" disabled={busy} onClick={onYes}>
          {yes}
        </button>
        <button type="button" className="quiet-button" onClick={onNo}>
          {no}
        </button>
      </div>
      {problem && (
        <p className="side-problem" role="alert">
          {problem}
        </p>
      )}
    </div>
  );
}

function TopicRow({ topic, which, open, onOpen, onChanged }: { topic: Topic; which: Which; open: boolean; onOpen: () => void; onChanged: (said: string, topic: string | null) => void }) {
  const [mode, setMode] = useState<'show' | 'rename' | 'join' | 'remove'>('show');
  const [name, setName] = useState(topic.topic);
  const [question, setQuestion] = useState('');
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const renameButton = useRef<HTMLButtonElement>(null);
  const removeButton = useRef<HTMLButtonElement>(null);
  const [back, setBack] = useState<RefObject<HTMLButtonElement | null> | null>(null);
  useEffect(() => {
    if (!back || mode !== 'show') return;
    back.current?.focus();
    setBack(null);
  }, [back, mode]);
  const cancel = (to: RefObject<HTMLButtonElement | null>) => {
    setMode('show');
    setProblem(null);
    setBack(to);
  };
  const everywhere = topic.meetings.length + topic.outside;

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
  const rename = () =>
    work(async () => {
      const n = await renameTopic(topic.topic, name);
      onChanged(`Renamed in ${count(n, 'meeting')}.`, name.trim().replace(/\s+/g, ' '));
    });
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (name.trim() === topic.topic) return cancel(renameButton);
    void work(async () => {
      const there = same(name, topic.topic) ? null : await topicUse(name, which);
      if (there?.topic) {
        setQuestion(`\u201c${there.topic}\u201d is already a topic, in ${count(there.meetings, 'meeting')}. Make the two one? This changes ${count(everywhere, 'meeting')}${outsideWords(topic.outside)}.`);
        setMode('join');
      } else if (topic.outside > 0) {
        setQuestion(`Rename \u201c${topic.topic}\u201d in ${count(everywhere, 'meeting')}${outsideWords(topic.outside)}?`);
        setMode('join');
      } else {
        const n = await renameTopic(topic.topic, name);
        onChanged(`Renamed in ${count(n, 'meeting')}.`, name.trim().replace(/\s+/g, ' '));
      }
    });
  };

  return (
    <li>
      <button type="button" className="model person-row" aria-expanded={open} onClick={onOpen}>
        <span className="model-text">
          <span className="model-name">{topic.topic}</span>
          <span className="model-note">
            {count(topic.meetings.length, 'meeting')}
            {topic.people.length > 0 && ` \u00b7 ${topic.people.slice(0, 4).map((p) => p.name).join(', ')}${topic.people.length > 4 ? ` and ${topic.people.length - 4} more` : ''}`}
          </span>
        </span>
      </button>
      {open && (
        <div className="person-panel" role="group" aria-label={`About ${topic.topic}`}>
          <Meetings meetings={topic.meetings} label={`Meetings about ${topic.topic}`} />
          {topic.people.length > 0 && (
            <p className="topic-people">
              {topic.people.map((p, i) => (
                <span key={p.id}>
                  {i > 0 && ', '}
                  <Link href={personHref(p.id)}>{p.name}</Link>
                </span>
              ))}{' '}
              spoke there.
            </p>
          )}
          {mode === 'show' && (
            <div className="topic-actions">
              <button ref={renameButton} type="button" className="quiet-button" onClick={() => { setName(topic.topic); setMode('rename'); }}>
                Rename
              </button>
              <button ref={removeButton} type="button" className="quiet-button" onClick={() => setMode('remove')}>
                Remove
              </button>
              {topic.by_person && <span className="model-note">You named this one, so finding topics again leaves it.</span>}
            </div>
          )}
          {mode === 'rename' && (
            <form className="topic-actions" onSubmit={submit}>
              <input
                autoFocus
                aria-label={`New name for ${topic.topic}`}
                className="topic-name"
                value={name}
                maxLength={60}
                onFocus={(e) => e.target.select()}
                onChange={(e) => setName(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Escape') {
                    e.preventDefault();
                    cancel(renameButton);
                  }
                }}
              />
              <button type="submit" className="settings-button" disabled={busy}>
                Rename
              </button>
              <button type="button" className="quiet-button" onClick={() => cancel(renameButton)}>
                Cancel
              </button>
              {problem && (
                <p className="side-problem" role="alert">
                  {problem}
                </p>
              )}
            </form>
          )}
          {mode === 'join' && <Ask text={question} yes="Rename" no="Keep it as it is" onYes={() => void rename()} onNo={() => cancel(renameButton)} busy={busy} problem={problem} />}
          {mode === 'remove' && (
            <Ask
              text={`Remove \u201c${topic.topic}\u201d from ${count(everywhere, 'meeting')}${outsideWords(topic.outside)}? Finding topics again does not bring it back.`}
              yes="Remove topic"
              no="Keep it"
              onYes={() =>
                void work(async () => {
                  const n = await removeTopic(topic.topic);
                  onChanged(`Removed \u201c${topic.topic}\u201d from ${count(n, 'meeting')}.`, null);
                })
              }
              onNo={() => cancel(removeButton)}
              busy={busy}
              problem={problem}
            />
          )}
        </div>
      )}
    </li>
  );
}

/** Who will read the transcripts, in one sentence; null when no model is chosen */
function modelWords(ai: AiView | null): { name: string; away: boolean } | null {
  const row = ai?.providers.find((p) => p.id === ai.provider);
  if (!ai || !row) return null;
  const address = row.id === 'ollama' ? ai.ollama_endpoint : row.id === 'custom-openai' ? (ai.custom?.endpoint ?? '') : '';
  let elsewhere = false;
  if (address) {
    try {
      const host = new URL(address).hostname;
      elsewhere = host !== 'localhost' && host !== '[::1]' && !/^127\./.test(host);
    } catch {
      elsewhere = true;
    }
  }
  return { name: ai.model && row.id !== 'builtin-ai' ? `${row.label} (${ai.model})` : row.label, away: row.cloud || elsewhere || !!ai.model_in_cloud };
}

export function TopicsView({ filters, first }: { filters: Filters; first: string | null }) {
  const [view, setView] = useState<View | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  /** Why finding topics ended early; the list loading again does not clear it */
  const [failed, setFailed] = useState<string | null>(null);
  const [said, setSaid] = useState<string | null>(null);
  const [open, setOpen] = useState<string | null>(first?.toLowerCase() ?? null);
  const [ai, setAi] = useState<AiView | null>(null);
  const [run, setRun] = useState<TopicsEvent | null>(null);
  const [stopping, setStopping] = useState(false);
  const [asking, setAsking] = useState(false);
  const [starting, setStarting] = useState(false);
  const heading = useRef<HTMLHeadingElement>(null);
  const findButton = useRef<HTMLButtonElement>(null);
  const againButton = useRef<HTMLButtonElement>(null);
  const { from, to, folder } = whichOf(filters);

  // Only the newest question's answer shows
  const turn = useRef(0);
  const load = useCallback(async () => {
    const mine = ++turn.current;
    try {
      const v = await topicsList({ from, to, folder });
      if (mine !== turn.current) return;
      setView(v);
      setProblem(null);
    } catch (e) {
      if (mine === turn.current) setProblem(problemText(e));
    }
  }, [from, to, folder]);
  const loaded = useRef(false);
  useEffect(() => {
    const t = window.setTimeout(() => void load(), loaded.current ? SETTLE_MS : 0);
    loaded.current = true;
    return () => {
      window.clearTimeout(t);
      turn.current += 1;
    };
  }, [load]);
  // What the choice was about is gone with it
  useEffect(() => setAsking(false), [from, to, folder]);

  useEffect(() => {
    aiSettings().then(setAi).catch(() => setAi(null));
    // A run started before this page was opened goes on
    topicsNow().then((r) => r && setRun(r)).catch(() => {});
  }, []);

  const latest = useRef(load);
  latest.current = load;
  useEffect(() => {
    if (!inApp()) return;
    let gone = false;
    let stop: (() => void) | null = null;
    void listen<TopicsEvent>(TOPICS_EVENT, ({ payload: e }) => {
      if (e.state === 'looking') {
        setRun(e);
      } else {
        setRun(null);
        setStopping(false);
        if (e.state === 'failed') setFailed(e.message ?? 'Finding topics stopped.');
        else setSaid(e.state === 'done' ? `Looked at ${count(e.of, 'meeting')}.` : `Stopped after ${count(e.looked, 'meeting')}. What was found is kept.`);
      }
      // Each meeting's topics show as they come
      if (e.state !== 'looking' || e.looked > 0) void latest.current();
    }).then((un) => {
      if (gone) un();
      else stop = un;
    });
    return () => {
      gone = true;
      stop?.();
    };
  }, []);

  // The control that was used goes away while topics are found, and comes back after
  const held = useRef<'find' | 'again' | null>(null);
  useEffect(() => {
    if (run || starting || !held.current) return;
    const lost = !document.activeElement || document.activeElement === document.body;
    const button = held.current === 'find' && !findButton.current?.disabled ? findButton.current : (againButton.current ?? findButton.current);
    if (lost) (button?.disabled ? heading.current : (button ?? heading.current))?.focus();
    held.current = null;
  }, [run, starting]);

  const find = async (again: boolean) => {
    if (starting || run) return;
    held.current = again ? 'again' : 'find';
    setStarting(true);
    setAsking(false);
    setFailed(null);
    setSaid(null);
    try {
      const of = await findTopics({ from, to, folder }, again);
      if (of > 0) setRun((r) => r ?? { state: 'looking', looked: 0, of });
    } catch (e) {
      setFailed(problemText(e));
    }
    setStarting(false);
  };

  const model = modelWords(ai);
  const waiting = view?.waiting ?? 0;
  return (
    <section aria-label="Topics" className="topics">
      <h2 ref={heading} tabIndex={-1} className="visually-hidden">
        Topics
      </h2>
      {model ? (
        <p className="model-note">
          {model.name} finds them, up to five a meeting, only when you press Find topics.{' '}
          {model.away ? 'It is not on this computer: the whole transcript of each meeting is sent to it.' : 'The transcripts stay on this computer.'}
        </p>
      ) : (
        ai && (
          <p className="model-note">
            Finding topics needs an AI model. <Link href="/settings/?section=summaries">Choose one in Settings, Summaries</Link>.
          </p>
        )
      )}
      {view && (
        <div className="topic-find">
          {run ? (
            <>
              <span role="status">{stopping ? 'Stopping\u2026' : `Reading meeting ${Math.min(run.looked + 1, run.of)} of ${run.of}`}</span>
              <button
                type="button"
                className="settings-button"
                disabled={stopping}
                onClick={() => {
                  setStopping(true);
                  void stopTopics().catch(() => setStopping(false));
                }}
              >
                Stop
              </button>
            </>
          ) : (
            <>
              <span>
                {view.meetings === 0
                  ? 'No meeting here has a transcript.'
                  : waiting === 0
                    ? 'Every meeting here with a transcript has been looked at.'
                    : `${count(waiting, 'meeting here has', 'meetings here have')} not been looked at for topics yet.`}
              </span>
              {waiting > 0 && (
                <button ref={findButton} type="button" className="settings-button" disabled={starting || !model} onClick={() => void find(false)}>
                  Find topics
                </button>
              )}
              {view.meetings > waiting && (
                <button ref={againButton} type="button" className="quiet-button" disabled={starting || !model} onClick={() => setAsking(true)}>
                  Look again
                </button>
              )}
            </>
          )}
        </div>
      )}
      {asking && !run && view && (
        <Ask
          text={`Ask about ${view.meetings === 1 ? 'this meeting' : `all ${view.meetings} meetings`} here again? New topics take the place of the ones found before. Those you renamed stay, and those you removed stay away.`}
          yes="Look again"
          no="Not now"
          onYes={() => void find(true)}
          onNo={() => {
            setAsking(false);
            againButton.current?.focus();
          }}
          busy={starting}
          problem={null}
        />
      )}
      <p className="model-note" role="status">
        {said}
      </p>
      {(failed ?? problem) && (
        <p className="problem" role="alert">
          {failed ?? problem}
        </p>
      )}
      {view && view.topics.length === 0 && !run && (
        <div className="nothing-yet">
          <PaperScrap seed={3} />
          <p>No topics in these meetings yet.</p>
        </div>
      )}
      {view && view.topics.length > 0 && (
        <ul className="model-list" aria-label="Topics">
          {view.topics.map((t) => {
            const id = t.topic.toLowerCase();
            return (
              <TopicRow
                key={id}
                topic={t}
                which={{ from, to, folder }}
                open={open === id}
                onOpen={() => setOpen(open === id ? null : id)}
                onChanged={(words, topic) => {
                  setSaid(words);
                  setFailed(null);
                  setOpen(topic?.toLowerCase() ?? null);
                  void load().then(() => heading.current?.focus());
                }}
              />
            );
          })}
        </ul>
      )}
    </section>
  );
}

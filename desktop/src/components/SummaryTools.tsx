'use client';

// What can be done with a summary beside writing it (parity), each in a small panel on the summary
// sheet: paste one's own, choose the language, change the model, and the question before a pasted
// summary is written over.

import { useRouter } from 'next/navigation';
import { useCallback, useEffect, useId, useState } from 'react';
import { aiSettings, pasteSummary, problemText, setSummaryLanguage, summaryLanguage } from '@/lib/api';
import { AUTO, languageName } from '@/lib/languages';
import { SETTINGS } from '@/lib/settings';
import { defaultLanguage, findLanguages, keepHere, keptHere, recentLanguages, rememberLanguage } from '@/lib/summaryLanguage';
import type { AiView, LanguageView } from '@/lib/types';
import { ModelChoice } from './settings/Summaries';

const escape = (close: () => void) => (e: React.KeyboardEvent) => {
  if (e.key !== 'Escape') return;
  e.preventDefault();
  e.stopPropagation();
  close();
};

export function PasteSummary({ meetingId, replaces, onSaved, onCancel }: { meetingId: string; replaces: boolean; onSaved: (markdown: string) => void; onCancel: () => void }) {
  const [draft, setDraft] = useState('');
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  return (
    <form
      className="summary-edit"
      aria-label="Paste my own summary"
      onSubmit={(e) => {
        e.preventDefault();
        setBusy(true);
        setProblem(null);
        pasteSummary(meetingId, draft)
          .then(onSaved)
          .catch((err) => {
            setProblem(problemText(err));
            setBusy(false);
          });
      }}
    >
      <p className="summary-note">From another AI, or written yourself. It is kept word for word{replaces ? ' and takes the place of the summary here' : ''}.</p>
      <textarea aria-label="Your summary" placeholder="Paste it here" value={draft} autoFocus spellCheck onChange={(e) => setDraft(e.target.value)} onKeyDown={(e) => e.key === 'Escape' && !draft.trim() && onCancel()} />
      <div className="buttons">
        <button type="submit" className="paper-button" disabled={busy || !draft.trim()}>
          Use this summary
        </button>
        <button type="button" className="quiet-button" onClick={onCancel}>
          Cancel
        </button>
      </div>
      {problem && (
        <p className="summary-problem" role="alert">
          {problem}
        </p>
      )}
    </form>
  );
}

/** Asked before the model writes over a summary the person pasted */
export function ReplaceAsk({ onYes, onNo }: { onYes: () => void; onNo: () => void }) {
  return (
    <div className="settings-ask summary-ask" role="group" aria-label="Replace your own summary?" onKeyDown={escape(onNo)}>
      <p>You pasted this summary yourself. A new one takes its place, and yours cannot be brought back.</p>
      <div className="buttons">
        <button type="button" className="quiet-button" onClick={onYes}>
          Replace mine
        </button>
        <button type="button" className="quiet-button" autoFocus onClick={onNo}>
          Keep mine
        </button>
      </div>
    </div>
  );
}

export type SummaryLanguage = {
  view: LanguageView | null;
  /** The meeting's own choice, wherever it is kept: a code, "auto" or null */
  chosen: string | null;
  choose: (code: string | null) => Promise<void>;
};

export function useSummaryLanguage(meetingId: string): SummaryLanguage {
  const [view, setView] = useState<LanguageView | null>(null);
  const [chosen, setChosen] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    setChosen(keptHere(meetingId));
    summaryLanguage(meetingId)
      .then((v) => {
        if (!live) return;
        setView(v);
        setChosen(v.language ?? keptHere(meetingId));
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [meetingId]);
  const choose = useCallback(
    async (code: string | null) => {
      const saved = await setSummaryLanguage(meetingId, code);
      keepHere(meetingId, saved ? null : code);
      if (code && code !== AUTO) rememberLanguage(code);
      setChosen(code);
    },
    [meetingId],
  );
  return { view, chosen, choose };
}

/** "German", or "Auto" and what that comes to */
export function languageNow({ view, chosen }: SummaryLanguage): string {
  const code = chosen ?? defaultLanguage();
  if (code && code !== AUTO) return languageName(code);
  return view?.found === 'one' ? `Auto (${languageName(view.code)})` : 'Auto';
}

export function LanguagePanel({ language, onDone }: { language: SummaryLanguage; onDone: () => void }) {
  const [query, setQuery] = useState('');
  const [problem, setProblem] = useState<string | null>(null);
  const [recents] = useState(() => recentLanguages());
  const name = useId();
  const usual = defaultLanguage();
  const { view, chosen } = language;
  const own = view?.found === 'one' ? `The meeting's own language: ${languageName(view.code)}` : view?.found === 'two' ? `${languageName(view.code)} and ${languageName(view.other)} are both spoken, so the model picks` : "The meeting's own language";
  const pick = (code: string | null) => {
    setProblem(null);
    language.choose(code).catch((e) => setProblem(problemText(e)));
  };
  const option = (value: string | null, label: string, hint?: string) => (
    <label key={value ?? 'usual'} className="choice">
      <input type="radio" name={name} checked={chosen === value} onChange={() => pick(value)} />
      <span className="choice-text">
        <span className="choice-label">{label}</span>
        {hint && <span className="choice-hint">{hint}</span>}
      </span>
    </label>
  );
  const found = findLanguages(query, recents);
  return (
    <section className="summary-panel" aria-label="Summary language" onKeyDown={escape(onDone)}>
      <div className="panel-head">
        <h3>Language of this summary</h3>
        <button type="button" className="quiet-button" onClick={onDone}>
          Done
        </button>
      </div>
      <div role="radiogroup" aria-label="Language of this summary">
        {usual ? (
          <>
            {option(null, `As in Settings: ${languageName(usual)}`)}
            {option(AUTO, 'Auto', own)}
          </>
        ) : (
          option(null, 'Auto', own)
        )}
        <input className="language-find" type="search" aria-label="Find a language" placeholder="Find a language" value={query} autoFocus onChange={(e) => setQuery(e.target.value)} />
        <div className="language-list">
          {found.map((l) => option(l.code, l.name))}
          {found.length === 0 && <p className="summary-note">No language by that name here.</p>}
        </div>
      </div>
      <p className="summary-note">Used the next time this summary is written.</p>
      {problem && (
        <p className="summary-problem" role="alert">
          {problem}
        </p>
      )}
    </section>
  );
}

/** The model choice from Settings, on the meeting page */
export function ModelPanel({ onDone }: { onDone: () => void }) {
  const router = useRouter();
  const [view, setView] = useState<AiView | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const act = useCallback(async (work: () => Promise<AiView>) => {
    setProblem(null);
    try {
      setView(await work());
    } catch (e) {
      setProblem(problemText(e));
    }
  }, []);
  useEffect(() => void act(aiSettings), [act]);
  return (
    <section className="summary-panel" aria-label="Summary model" onKeyDown={escape(onDone)}>
      <div className="panel-head">
        <h3>Summary model</h3>
        <button type="button" className="quiet-button" autoFocus onClick={onDone}>
          Done
        </button>
      </div>
      <p className="summary-note">The same choice as in Settings, for every meeting.</p>
      {problem && (
        <p className="summary-problem" role="alert">
          {problem}
        </p>
      )}
      {view && <ModelChoice view={view} act={act} goTo={(id) => router.push(`/settings/?section=${SETTINGS.find((s) => s.id === id)?.section ?? 'summaries'}`)} />}
    </section>
  );
}

'use client';

// The parts of Settings, Summaries for each kind of model (parity): the built-in models with their
// downloads, Ollama's own models, a server's finer settings, a test of the chosen one, about what
// a cloud summary costs, and which models suit this computer.

import { useCallback, useEffect, useRef, useState } from 'react';
import {
  aiChoose,
  aiSettings,
  cancelPullOllama,
  cancelSummaryModel,
  deleteOllama,
  deleteSummaryModel,
  downloadSummaryModel,
  inApp,
  modelGuide,
  ollamaModels,
  onOllama,
  onSummaryModel,
  openPricePage,
  problemText,
  pullOllama,
  speedTest,
  stopSpeedTest,
  testModel,
} from '@/lib/api';
import { size } from '@/lib/format';
import { costGuide } from '@/lib/prices';
import type { AiView, BuiltInRow, DownloadEvent, ModelGuide, OllamaModel, Tried, Tuning } from '@/lib/types';
import { say } from '../Handoff';
import { Setting } from './parts';

export type Act = (work: () => Promise<AiView>) => Promise<void>;

/** "12 seconds", or "0.4 seconds" for a quick one */
export function seconds(s: number): string {
  const n = s < 10 ? Math.max(0.1, Math.round(s * 10) / 10) : Math.round(s);
  return `${n} ${n === 1 ? 'second' : 'seconds'}`;
}

function Progress({ share }: { share: number }) {
  return (
    <span className="progress" aria-hidden="true">
      <span style={{ width: `${share * 100}%` }} />
    </span>
  );
}

// ===== Built-in models =====

export function BuiltInModels({ view, act }: { view: AiView; act: Act }) {
  const [live, setLive] = useState<Record<string, DownloadEvent>>({});
  const doing = useRef(act);
  doing.current = act;
  useEffect(() => {
    if (!inApp()) return;
    const stop = onSummaryModel((e) => {
      setLive((l) => ({ ...l, [e.model]: e }));
      if (e.state !== 'downloading') void doing.current(aiSettings);
    });
    return () => void stop.then((un) => un()).catch(() => {});
  }, []);
  // The one that suits this computer first
  const rows = [...view.built_in].sort((a, b) => Number(b.recommended ?? false) - Number(a.recommended ?? false));
  return (
    <ul className="model-list summary-models" aria-label="Built-in models">
      {rows.map((m) => (
        <BuiltIn key={m.id} model={m} live={live[m.id]} inUse={view.provider === 'builtin-ai' && view.model === m.id} act={act} />
      ))}
    </ul>
  );
}

function BuiltIn({ model: m, live, inUse, act }: { model: BuiltInRow; live?: DownloadEvent; inUse: boolean; act: Act }) {
  const [confirming, setConfirming] = useState(false);
  const [pressed, setPressed] = useState(false);
  const bytes = m.size ?? m.size_mb * 1024 * 1024;
  const state = m.state ?? (m.downloaded ? 'installed' : 'missing');
  const downloading = live ? live.state === 'downloading' : (m.downloading ?? false);
  const done = live?.state === 'downloading' ? live.done : state === 'partial' ? (m.bytes ?? 0) : 0;
  const share = Math.min(1, done / bytes);
  const percent = `${Math.floor(share * 100)}%`;
  const checking = downloading && share >= 1;
  const status = checking
    ? 'Checking the file'
    : downloading
      ? `Downloading, ${percent}`
      : state === 'installed'
        ? inUse
          ? 'In use'
          : 'Downloaded'
        : state === 'set_aside'
          ? 'Failed its check: download it again'
          : state === 'partial'
            ? `Paused at ${percent}`
            : 'Not downloaded';
  const run = (work: () => Promise<unknown>) => {
    setPressed(true);
    return act(async () => {
      await work();
      return aiSettings();
    }).finally(() => setPressed(false));
  };
  return (
    <li className="model" data-chosen={inUse && state === 'installed'} aria-label={m.label}>
      <div className="model-text">
        <span className="model-name">{m.label}</span>
        <span className="model-note">
          {m.recommended && <strong>Recommended for this computer. </strong>}
          {m.note} {size(bytes).replace(' ', '\u00a0')}.
        </span>
        <span className="model-status" role="status">
          {status}
        </span>
        {downloading && <Progress share={share} />}
        {live?.state === 'failed' && live.message && <span className="model-problem">{live.message}</span>}
      </div>
      <div className="model-actions">
        {downloading ? (
          <button type="button" className="quiet-button" onClick={() => void run(() => cancelSummaryModel(m.id))}>
            Cancel
          </button>
        ) : confirming ? (
          <>
            <span className="ask">Delete {size(state === 'partial' ? (m.bytes ?? 0) : bytes)}?</span>
            <button type="button" className="quiet-button" onClick={() => void act(() => deleteSummaryModel(m.id)).then(() => setConfirming(false))}>
              Delete
            </button>
            <button type="button" className="quiet-button" autoFocus onClick={() => setConfirming(false)}>
              Keep
            </button>
          </>
        ) : (
          <>
            {state === 'installed' && !inUse && (
              <button type="button" className="settings-button" onClick={() => void act(() => aiChoose({ provider: 'builtin-ai', model: m.id }))}>
                Use
              </button>
            )}
            {state !== 'installed' && (
              <button type="button" className="settings-button" disabled={pressed} onClick={() => void run(() => downloadSummaryModel(m.id))}>
                {state === 'partial' ? 'Resume' : 'Download'}
              </button>
            )}
            {(state === 'installed' || state === 'partial') && (
              <button type="button" className="quiet-button" onClick={() => setConfirming(true)}>
                Delete
              </button>
            )}
          </>
        )}
      </div>
    </li>
  );
}

// ===== Ollama's own models =====

export function OllamaModels({ onReady }: { onReady: (model: string) => void }) {
  const [list, setList] = useState<OllamaModel[] | null>(null);
  const [name, setName] = useState('');
  const [live, setLive] = useState<DownloadEvent | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [confirming, setConfirming] = useState<string | null>(null);
  const ready = useRef(onReady);
  ready.current = onReady;
  const read = useCallback(async () => {
    setProblem(null);
    try {
      setList(await ollamaModels());
    } catch (e) {
      setProblem(problemText(e));
    }
  }, []);
  useEffect(() => {
    if (!inApp()) return;
    const stop = onOllama((e) => {
      setLive(e);
      if (e.state === 'ready') {
        setName('');
        void read();
        ready.current(e.model);
      }
    });
    return () => void stop.then((un) => un()).catch(() => {});
  }, [read]);
  const downloading = live?.state === 'downloading';
  const share = live?.total ? Math.min(1, live.done / live.total) : 0;
  return (
    <>
      <label htmlFor="ollama-pull">Get a model</label>
      <form
        className="field"
        onSubmit={(e) => {
          e.preventDefault();
          setProblem(null);
          setLive(null);
          pullOllama(name).catch((err) => setProblem(problemText(err)));
        }}
      >
        <input id="ollama-pull" value={name} placeholder="llama3.2" disabled={downloading} onChange={(e) => setName(e.target.value)} spellCheck={false} />
        {downloading ? (
          <button type="button" className="quiet-button" onClick={() => void cancelPullOllama().catch(() => {})}>
            Cancel
          </button>
        ) : (
          <button type="submit" className="quiet-button" disabled={!name.trim()}>
            Download
          </button>
        )}
        <button type="button" className="quiet-button" onClick={() => void read()}>
          Show downloaded
        </button>
      </form>
      <div className="hint">
        <span role="status">
          {downloading
            ? live.total
              ? `Ollama is downloading ${live.model}, ${Math.floor(share * 100)}% of this part (${size(live.total)})`
              : `Ollama is looking for ${live.model}`
            : live?.state === 'ready'
              ? `${live.model} is downloaded.`
              : live?.state === 'cancelled'
                ? 'Stopped. Download it again to go on from there.'
                : 'Type a name from the Ollama library. Ollama downloads and keeps it.'}
        </span>
        {downloading && <Progress share={share} />}
      </div>
      {(problem || live?.state === 'failed') && (
        <p className="hint model-problem" role="alert">
          {problem ?? live?.message}
        </p>
      )}
      {list && (
        <ul className="ollama-list" aria-label="Models in Ollama">
          {list.length === 0 && <li>None yet.</li>}
          {list.map((m) => (
            <li key={m.name}>
              <span>
                {m.name} <span className="model-note">{m.elsewhere ? 'Runs in Ollama\u2019s cloud' : size(m.size)}</span>
              </span>
              {confirming === m.name ? (
                <>
                  <span className="ask">Delete it from Ollama?</span>
                  <button
                    type="button"
                    className="quiet-button"
                    onClick={() => {
                      setConfirming(null);
                      deleteOllama(m.name)
                        .then(setList)
                        .catch((e) => setProblem(problemText(e)));
                    }}
                  >
                    Delete
                  </button>
                  <button type="button" className="quiet-button" autoFocus onClick={() => setConfirming(null)}>
                    Keep
                  </button>
                </>
              ) : (
                <button type="button" className="quiet-button" aria-label={`Delete ${m.name}`} onClick={() => setConfirming(m.name)}>
                  Delete
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
    </>
  );
}

// ===== A server's finer settings =====

export type TuningText = { context: string; most: string; temperature: string; topP: string };

export function tuningText(c: AiView['custom']): TuningText {
  // Stored as 32-bit numbers, so 0.3 comes back as 0.30000001192092896
  const text = (n: number | null | undefined) => (n == null ? '' : String(Number(n.toFixed(4))));
  return { context: text(c?.contextSize), most: text(c?.maxTokens), temperature: text(c?.temperature), topP: text(c?.topP) };
}

/** What was typed as numbers (a comma counts as a point), or the field that is not one */
export function readTuning(t: TuningText): { tuning: Tuning } | { problem: string } {
  const number = (text: string) => (text.trim() ? Number(text.trim().replace(',', '.')) : null);
  const tuning = { context_size: number(t.context), max_tokens: number(t.most), temperature: number(t.temperature), top_p: number(t.topP) };
  const whole = (n: number | null) => n === null || (Number.isInteger(n) && n >= 0);
  if (!whole(tuning.context_size)) return { problem: 'The context size should be a whole number.' };
  if (!whole(tuning.max_tokens)) return { problem: 'The longest answer should be a whole number.' };
  if (Number.isNaN(tuning.temperature)) return { problem: 'The temperature should be a number, such as 0.3.' };
  if (Number.isNaN(tuning.top_p)) return { problem: 'Top P should be a number, such as 0.9.' };
  return { tuning };
}

export function TuningFields({ value, onChange }: { value: TuningText; onChange: (value: TuningText) => void }) {
  const field = (key: keyof TuningText, id: string, label: string, placeholder: string, hint: string) => (
    <>
      <label htmlFor={id}>{label}</label>
      <div className="field">
        <input id={id} className="short" inputMode="decimal" value={value[key]} placeholder={placeholder} aria-describedby={`${id}-hint`} onChange={(e) => onChange({ ...value, [key]: e.target.value })} />
        <span className="beside" id={`${id}-hint`}>
          {hint}
        </span>
      </div>
    </>
  );
  return (
    <>
      {field('context', 'ai-context', 'Context size', '8192', 'How much the model can read at once, in tokens.')}
      {field('most', 'ai-most', 'Longest answer', 'Auto', 'In tokens.')}
      {field('temperature', 'ai-temperature', 'Temperature', "Server's", '0 is steady, 2 is loose.')}
      {field('topP', 'ai-top-p', 'Top P', "Server's", 'Up to 1. Lower keeps to likelier words.')}
    </>
  );
}

/** Saves what is typed (when there is anything to), then asks the model for one word */
export function TestConnection({ before }: { before?: () => Promise<boolean> }) {
  const [busy, setBusy] = useState(false);
  const [said, setSaid] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const run = async () => {
    setBusy(true);
    setSaid(null);
    setProblem(null);
    try {
      if (before && !(await before())) return;
      const t = await testModel();
      setSaid(`It works: ${t.model} answered in ${seconds(t.seconds)}.`);
    } catch (e) {
      setProblem(problemText(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="test-line">
      <button type="button" className="settings-button" disabled={busy} onClick={() => void run()}>
        {busy ? 'Testing' : 'Test connection'}
      </button>
      <span role="status">{said}</span>
      {problem && (
        <span className="model-problem" role="alert">
          {problem}
        </span>
      )}
    </div>
  );
}

// ===== About what it costs =====

export function Cost({ provider, model, onUse }: { provider: string; model: string; onUse: (model: string) => void }) {
  const g = costGuide(provider, model);
  if (!g) return null;
  const date = new Date(`${g.checked}T12:00:00Z`).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC' });
  return (
    <div className="cost" role="note" aria-label="Cost">
      <p>
        {model && (g.chosen ? `A summary of a one-hour meeting costs ${g.chosen} with this model. ` : 'There is no price on file for this model. ')}
        {g.same ? (
          'It is the one suggested for a low cost.'
        ) : (
          <>
            {`${g.suggested.id} costs ${g.suggested.cost}. `}
            <button type="button" className="text-link" onClick={() => onUse(g.suggested.id)}>
              Use {g.suggested.id}
            </button>
          </>
        )}
      </p>
      <p>
        {g.note && `${g.note} `}
        Prices checked {date}; the current ones are on the{' '}
        <button type="button" className="text-link" title={g.page} onClick={() => void openPricePage(provider).catch((e) => say(problemText(e)))}>
          price page
        </button>
        .
      </p>
    </div>
  );
}

// ===== What suits this computer =====

export function Guide({ view, goTo }: { view: AiView; goTo: (setting: string) => void }) {
  const [guide, setGuide] = useState<ModelGuide | null>(null);
  const [busy, setBusy] = useState(false);
  const [tried, setTried] = useState<Tried | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    modelGuide()
      .then(setGuide)
      .catch(() => {});
    return () => void stopSpeedTest().catch(() => {});
  }, []);
  // A time is only true of the model it was taken with
  useEffect(() => setTried(null), [view.provider, view.model]);
  const local = view.provider === 'builtin-ai' || (!view.model_in_cloud && (view.provider === 'ollama' || view.provider === 'custom-openai'));
  const run = async () => {
    setBusy(true);
    setTried(null);
    setProblem(null);
    try {
      setTried(await speedTest());
    } catch (e) {
      const why = problemText(e);
      if (why !== 'Stopped.') setProblem(why);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Setting id="model-guide" label="What suits this computer" wide hint="Worked out here. Nothing about this computer is sent anywhere.">
      {guide && (
        <div className="guide">
          <p>This computer: {guide.computer}.</p>
          <dl>
            <dt>For summaries</dt>
            <dd>
              <strong>{guide.summary.label}.</strong> {guide.summary.why}
            </dd>
            <dt>For transcripts</dt>
            <dd>
              <strong>{guide.speech.label}.</strong> {guide.speech.why} For other languages, <strong>{guide.other_languages.label}</strong>. {guide.other_languages.why}{' '}
              <button type="button" className="text-link" onClick={() => goTo('speech-model')}>
                Speech models
              </button>
            </dd>
          </dl>
          {local && (
            <div className="test-line">
              <button type="button" className="settings-button" onClick={() => (busy ? void stopSpeedTest().catch(() => {}) : void run())}>
                {busy ? 'Stop' : 'Test speed'}
              </button>
              <span role="status">
                {busy
                  ? 'Summarising a made-up three-minute meeting'
                  : tried
                    ? `${view.built_in.find((m) => m.id === tried.model)?.label.split(',')[0] ?? tried.model} summarised a made-up three-minute meeting in ${seconds(tried.seconds)}.`
                    : 'Times the chosen model on a made-up meeting.'}
              </span>
              {problem && (
                <span className="model-problem" role="alert">
                  {problem}
                </span>
              )}
            </div>
          )}
        </div>
      )}
    </Setting>
  );
}

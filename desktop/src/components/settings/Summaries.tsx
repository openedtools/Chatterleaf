'use client';

// Settings, Summaries: which model writes summaries and names (also used by Ask and the transcript
// check), its model, address and key, and automatic names. Models on this computer come first;
// cloud models can be chosen only while cloud services are allowed (Privacy). Keys go in and
// never come back out: the page only learns whether one is saved.

import { isLoopback, unencrypted } from '@/lib/settings';
import { useEffect, useState } from 'react';
import { aiChoose, aiModels, aiSetKey } from '@/lib/api';
import type { AiView, ProviderRow } from '@/lib/types';
import { Choices, Setting, Switch } from './parts';
import { BuiltInModels, Cost, Guide, OllamaModels, readTuning, TestConnection, TuningFields, tuningText } from './SummaryModels';
import { NameFormatSetting, SummaryHabits } from './SummaryHabits';

/** The order people look for them in: this computer first, then the best-known services */
const ORDER = ['builtin-ai', 'claude', 'openai', 'gemini', 'ollama', 'custom-openai', 'groq', 'openrouter'];

function note(p: ProviderRow, view: AiView): string {
  if (p.kind === 'built_in') return 'Runs on this computer. Nothing leaves it.';
  if (p.id === 'ollama') {
    if (!isLoopback(view.ollama_endpoint)) return 'Runs on another computer through Ollama, so the transcript and notes go there.';
    if (view.provider === p.id && view.model_in_cloud) return 'The model chosen runs in Ollama\u2019s cloud, so the transcript and notes go there.';
    return 'Runs on this computer through Ollama, except its cloud models.';
  }
  if (p.id === 'custom-openai') return 'LM Studio, or another server that speaks the OpenAI format.';
  return `Sends the transcript and notes to ${p.label}, also for automatic names and summaries.`;
}

type Act = (work: () => Promise<AiView>) => Promise<void>;

export function SummariesSection({
  view,
  act,
  autoName,
  setAutoName,
  goTo,
}: {
  view: AiView;
  act: Act;
  autoName: boolean;
  setAutoName: (on: boolean) => void;
  goTo: (setting: string) => void;
}) {
  return (
    <>
      <ModelChoice view={view} act={act} goTo={goTo} />
      <Guide view={view} goTo={goTo} />
      <SummaryHabits />
      <Setting id="auto-name" label="Name meetings automatically" hint="A meeting with its first, dated name gets one from its topic, once it is recorded or summarised. A name you typed is never changed.">
        <Switch on={autoName} onChange={setAutoName} labelledBy="auto-name-label" />
      </Setting>
      <NameFormatSetting />
    </>
  );
}

/** Who writes summaries, and that model's details (also shown from a meeting's summary) */
export function ModelChoice({ view, act, goTo }: { view: AiView; act: Act; goTo: (setting: string) => void }) {
  const rank = (id: string) => (ORDER.includes(id) ? ORDER.indexOf(id) : ORDER.length);
  const providers = [...view.providers].sort((a, b) => rank(a.id) - rank(b.id));
  const chosen = view.providers.find((p) => p.id === view.provider) ?? null;
  return (
    <>
      <Setting
        id="summary-model"
        label="Who writes summaries"
        wide
        hint={
          view.allow_cloud ? (
            'Also used for names, Ask and the transcript check.'
          ) : (
            <>
              Cloud models need{' '}
              <button type="button" className="text-link" onClick={() => goTo('cloud')}>
                cloud services allowed
              </button>{' '}
              in Privacy.
            </>
          )
        }
      >
        <Choices
          name="provider"
          labelledBy="summary-model-label"
          value={view.provider}
          onChange={(provider) => void act(() => aiChoose({ provider }))}
          options={providers.map((p) => {
            const blocked = p.cloud && !view.allow_cloud;
            const status = p.needs_key && !p.has_key ? ' Needs an API key.' : '';
            return { value: p.id, label: p.label, hint: blocked ? 'Needs cloud services allowed.' : note(p, view) + (view.provider === p.id ? status : ''), disabled: blocked && view.provider !== p.id };
          })}
        />
      </Setting>
      {chosen && <Detail key={chosen.id} view={view} provider={chosen} act={act} />}
      {/* Nothing chosen yet: a model to download is the way to start without a key */}
      {!chosen && (
        <>
          <p className="start-here">To start without a key, download a model that runs on this computer. The first one is then used by itself.</p>
          <BuiltInModels view={view} act={act} />
        </>
      )}
    </>
  );
}

function Detail({ view, provider: p, act }: { view: AiView; provider: ProviderRow; act: Act }) {
  const [model, setModel] = useState(view.model);
  const [listed, setListed] = useState<string[] | null>(p.id === 'claude' ? view.claude_models : null);
  const [listing, setListing] = useState(false);
  const [listProblem, setListProblem] = useState<string | null>(null);
  const [key, setKey] = useState('');
  const [endpoint, setEndpoint] = useState(p.id === 'ollama' ? view.ollama_endpoint : view.custom?.endpoint ?? 'http://localhost:1234/v1');
  const [tuning, setTuning] = useState(() => tuningText(view.custom));
  const [tuningProblem, setTuningProblem] = useState<string | null>(null);

  const open = unencrypted(endpoint);

  useEffect(() => setModel(view.model), [view.model]);

  const load = async () => {
    setListing(true);
    setListProblem(null);
    try {
      setListed(await aiModels(p.id));
    } catch (e) {
      setListProblem(String(e));
    } finally {
      setListing(false);
    }
  };

  if (p.kind === 'built_in') {
    const downloaded = view.built_in.filter((m) => m.downloaded);
    return (
      <>
        {(downloaded.length > 0 || !view.helper_found) && (
          <div className="ai-detail">
            {downloaded.length > 0 && (
              <>
                <label htmlFor="builtin-model">Model</label>
                <div className="field">
                  <select id="builtin-model" value={view.model} onChange={(e) => act(() => aiChoose({ provider: p.id, model: e.target.value }))}>
                    {!downloaded.some((m) => m.id === view.model) && <option value={view.model}>Choose a model</option>}
                    {downloaded.map((m) => (
                      <option key={m.id} value={m.id}>
                        {m.label}
                      </option>
                    ))}
                  </select>
                </div>
              </>
            )}
            {!view.helper_found && <p className="hint">The helper that runs these models is not in this copy of the app.</p>}
          </div>
        )}
        <BuiltInModels view={view} act={act} />
      </>
    );
  }

  /** Saves the model with the address and, for a server, its finer settings; false when a number is wrong */
  const saveModel = async (value: string): Promise<boolean> => {
    const fine = p.id === 'custom-openai' ? readTuning(tuning) : null;
    setTuningProblem(fine && 'problem' in fine ? fine.problem : null);
    if (fine && 'problem' in fine) return false;
    let saved = false;
    await act(async () => {
      const next = await aiChoose({
        provider: p.id,
        model: value,
        endpoint: p.id === 'ollama' || p.id === 'custom-openai' ? endpoint : null,
        context_size: null,
        tuning: fine ? fine.tuning : null,
      });
      saved = true;
      return next;
    });
    return saved;
  };

  return (
    <div className="ai-detail">
      {(p.id === 'ollama' || p.id === 'custom-openai') && (
        <>
          <label htmlFor="ai-endpoint">Address</label>
          <div className="field">
            <input id="ai-endpoint" value={endpoint} onChange={(e) => setEndpoint(e.target.value)} spellCheck={false} />
            <button type="button" className="quiet-button" onClick={() => void saveModel(model)}>
              Save
            </button>
          </div>
          {open && <p className="hint">This address is not encrypted (http), so others on the same network could read what is sent, the key included. Use https if the server offers it.</p>}
        </>
      )}
      <label htmlFor="ai-model">Model</label>
      <div className="field">
        {listed && listed.length > 0 ? (
          <select id="ai-model" value={listed.includes(model) ? model : ''} onChange={(e) => void saveModel(e.target.value)}>
            {!listed.includes(model) && <option value="">{model || 'Choose a model'}</option>}
            {listed.map((m) => (
              <option key={m} value={m}>
                {m}
              </option>
            ))}
          </select>
        ) : (
          <>
            <input id="ai-model" value={model} placeholder="Model name" onChange={(e) => setModel(e.target.value)} spellCheck={false} />
            <button type="button" className="quiet-button" onClick={() => void saveModel(model)}>
              Save
            </button>
          </>
        )}
        <button type="button" className="quiet-button" onClick={load} disabled={listing}>
          {listing ? 'Loading' : 'List models'}
        </button>
      </div>
      {listProblem && <p className="hint model-problem">{listProblem}</p>}
      {view.model_in_cloud && (
        <p className="hint">
          This model runs in Ollama&apos;s cloud, not on this computer.
          {!view.allow_cloud && ' Cloud services are off, so it is not used. Allow them in Privacy, or choose another model.'}
        </p>
      )}
      {p.id === 'custom-openai' && (
        <>
          <TuningFields value={tuning} onChange={setTuning} />
          <div className="hint">
            <button type="button" className="quiet-button" onClick={() => void saveModel(model)}>
              Save these
            </button>
            {tuningProblem && (
              <span className="model-problem" role="alert">
                {' '}
                {tuningProblem}
              </span>
            )}
          </div>
        </>
      )}
      {p.id === 'ollama' && <OllamaModels onReady={(m) => !view.model && void saveModel(m)} />}
      <label htmlFor="ai-key">API key</label>
      <div className="field">
        <input
          id="ai-key"
          type="password"
          autoComplete="off"
          value={key}
          placeholder={p.has_key ? 'Saved. Type to replace it.' : p.needs_key ? 'Needed' : 'Optional'}
          onChange={(e) => setKey(e.target.value)}
        />
        <button
          type="button"
          className="quiet-button"
          disabled={!key.trim()}
          onClick={() => {
            const k = key;
            setKey('');
            void act(() => aiSetKey(p.id, k));
          }}
        >
          Save key
        </button>
        {p.has_key && (
          <button type="button" className="quiet-button" onClick={() => act(() => aiSetKey(p.id, ''))}>
            Remove key
          </button>
        )}
      </div>
      <p className="hint">Kept in the system&apos;s credential store, never shown again.</p>
      {p.cloud && <Cost provider={p.id} model={view.model} onUse={(m) => void saveModel(m)} />}
      <TestConnection before={() => saveModel(model)} />
    </div>
  );
}

'use client';

// Summaries and names on the Models page: which model writes them, its model name, address and
// key, and the switch for cloud services. Plain and temporary: the Settings design comes in AE5.
// Keys go in and never come back out; the page only learns whether one is saved.

import { useCallback, useEffect, useState } from 'react';
import { aiChoose, aiModels, aiSetCloud, aiSetKey, aiSettings } from '@/lib/api';
import type { AiView, ProviderRow } from '@/lib/types';

function note(p: ProviderRow): string {
  if (p.kind === 'built_in') return 'Runs on this computer. Nothing leaves it.';
  if (p.id === 'ollama') return 'Runs on this computer through Ollama.';
  if (p.id === 'custom-openai') return 'LM Studio, or any server that speaks the OpenAI format.';
  return `Cloud: the transcript and notes go to ${p.label} when you ask for a summary or a name.`;
}

export function AiSection() {
  const [view, setView] = useState<AiView | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [asking, setAsking] = useState(false);

  useEffect(() => {
    aiSettings()
      .then(setView)
      .catch((e) => setProblem(String(e)));
  }, []);

  const act = useCallback(async (work: () => Promise<AiView>) => {
    setProblem(null);
    try {
      setView(await work());
    } catch (e) {
      setProblem(String(e));
    }
  }, []);

  if (!view) return problem ? <p className="problem" role="alert">{problem}</p> : null;

  return (
    <section className="engine ai-providers" aria-label="Summaries and names">
      <h2 className="section-title">Summaries and names</h2>
      <p className="about">The model you choose writes meeting summaries and names. On this computer, nothing you say leaves it.</p>
      {problem && (
        <p className="problem" role="alert" style={{ margin: '8px 0 0', maxWidth: 'none' }}>
          {problem}
        </p>
      )}
      <ul className="model-list">
        {view.providers.map((p) => {
          const chosen = view.provider === p.id;
          const blocked = p.cloud && !view.allow_cloud;
          let status = chosen ? 'In use' : '';
          if (!chosen && blocked) status = 'Needs cloud services on';
          if (p.needs_key && !p.has_key) status = chosen ? 'In use, needs an API key' : status || 'Needs an API key';
          return (
            <li key={p.id} style={{ display: 'contents' }}>
              <div className="model" data-chosen={chosen} aria-label={p.label} role="group">
                <div className="model-text">
                  <span className="model-name">{p.label}</span>
                  <span className="model-note">{note(p)}</span>
                  {status && (
                    <span className="model-status" role="status">
                      {status}
                    </span>
                  )}
                </div>
                <div className="model-actions">
                  {!chosen && (
                    <button type="button" className="paper-button" disabled={blocked} onClick={() => act(() => aiChoose({ provider: p.id }))}>
                      Use
                    </button>
                  )}
                </div>
              </div>
              {chosen && <Detail view={view} provider={p} act={act} />}
            </li>
          );
        })}
      </ul>

      <div className="cloud-switch">
        <input
          id="allow-cloud"
          type="checkbox"
          checked={view.allow_cloud}
          onChange={(e) => {
            if (e.target.checked) setAsking(true);
            else act(() => aiSetCloud(false));
          }}
        />
        <label htmlFor="allow-cloud">
          Allow cloud services
          <p className="about">Off by default. Cloud models are offered only while this is on.</p>
        </label>
      </div>
      {asking && (
        <div className="cloud-ask" role="dialog" aria-label="Allow cloud services?">
          <p>
            With this on, when you ask for a summary or a name with a cloud model, the meeting&apos;s transcript and your notes are sent to that company. Nothing is
            sent until you choose one and ask.
          </p>
          <div className="buttons">
            <button
              type="button"
              className="paper-button"
              onClick={() => {
                setAsking(false);
                act(() => aiSetCloud(true));
              }}
            >
              Turn on
            </button>
            <button type="button" className="quiet-button" onClick={() => setAsking(false)}>
              Keep off
            </button>
          </div>
        </div>
      )}
    </section>
  );
}

function Detail({ view, provider: p, act }: { view: AiView; provider: ProviderRow; act: (work: () => Promise<AiView>) => Promise<void> }) {
  const [model, setModel] = useState(view.model);
  const [listed, setListed] = useState<string[] | null>(p.id === 'claude' ? view.claude_models : null);
  const [listing, setListing] = useState(false);
  const [listProblem, setListProblem] = useState<string | null>(null);
  const [key, setKey] = useState('');
  const [endpoint, setEndpoint] = useState(p.id === 'ollama' ? view.ollama_endpoint : view.custom?.endpoint ?? 'http://localhost:1234/v1');
  const [context, setContext] = useState(String(view.custom?.contextSize ?? ''));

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
      <div className="ai-detail">
        <label htmlFor="builtin-model">Model</label>
        <div className="field">
          {downloaded.length > 0 ? (
            <select id="builtin-model" value={view.model} onChange={(e) => act(() => aiChoose({ provider: p.id, model: e.target.value }))}>
              {downloaded.map((m) => (
                <option key={m.id} value={m.id}>
                  {m.label}
                </option>
              ))}
            </select>
          ) : (
            <span>None downloaded yet.</span>
          )}
        </div>
        <p className="hint">
          {view.helper_found ? '' : 'The helper that runs these models is not in this copy of the app. '}
          Downloads of built-in models come with Settings; models the earlier app downloaded are used as they are.
        </p>
      </div>
    );
  }

  const saveModel = (value: string) =>
    act(() =>
      aiChoose({
        provider: p.id,
        model: value,
        endpoint: p.id === 'ollama' || p.id === 'custom-openai' ? endpoint : null,
        context_size: p.id === 'custom-openai' && context ? Number(context) : null,
      }),
    );

  return (
    <div className="ai-detail">
      {(p.id === 'ollama' || p.id === 'custom-openai') && (
        <>
          <label htmlFor="ai-endpoint">Address</label>
          <div className="field">
            <input id="ai-endpoint" value={endpoint} onChange={(e) => setEndpoint(e.target.value)} spellCheck={false} />
            <button type="button" className="quiet-button" onClick={() => saveModel(model)}>
              Save
            </button>
          </div>
        </>
      )}
      <label htmlFor="ai-model">Model</label>
      <div className="field">
        {listed && listed.length > 0 ? (
          <select id="ai-model" value={listed.includes(model) ? model : ''} onChange={(e) => saveModel(e.target.value)}>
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
            <button type="button" className="quiet-button" onClick={() => saveModel(model)}>
              Save
            </button>
          </>
        )}
        <button type="button" className="quiet-button" onClick={load} disabled={listing}>
          {listing ? 'Loading' : 'List models'}
        </button>
      </div>
      {listProblem && <p className="hint model-problem">{listProblem}</p>}
      {p.id === 'custom-openai' && (
        <>
          <label htmlFor="ai-context">Context size</label>
          <div className="field">
            <input id="ai-context" inputMode="numeric" value={context} placeholder="8192" onChange={(e) => setContext(e.target.value.replace(/\D/g, ''))} style={{ width: 120 }} />
            <button type="button" className="quiet-button" onClick={() => saveModel(model)}>
              Save
            </button>
          </div>
        </>
      )}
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
    </div>
  );
}

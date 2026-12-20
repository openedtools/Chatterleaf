'use client';

// Models: speech models (list, download, cancel, delete, choose the one that transcribes) and the
// model that writes summaries and names. A plain, temporary page: the finished Settings design
// comes in AE5.

import { useCallback, useEffect, useState } from 'react';
import { cancelDownload, deleteModel, downloadModel, inApp, onDownload, selectModel, speechModels } from '@/lib/api';
import { languageReach, size } from '@/lib/format';
import { AiSection } from '@/components/AiSection';
import type { DownloadEvent, EngineKind, ModelRow, ModelsView } from '@/lib/types';

type Live = Record<string, DownloadEvent>;

const ENGINES: { engine: EngineKind; title: string; about: string }[] = [
  { engine: 'parakeet', title: 'Parakeet', about: 'The default. Fast and accurate in 25 European languages.' },
  { engine: 'whisper', title: 'Whisper', about: 'For meetings in other languages: about 100 of them. Larger models are more accurate and slower.' },
];

export default function ModelsPage() {
  const [view, setView] = useState<ModelsView | null>(null);
  const [live, setLive] = useState<Live>({});
  const [problem, setProblem] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      setView(await speechModels());
    } catch (e) {
      setProblem(String(e));
    }
  }, []);

  useEffect(() => {
    if (!inApp()) {
      setProblem('This page lists speech models only inside the Chatterleaf app.');
      return;
    }
    let stop: (() => void) | null = null;
    let live = true;
    onDownload((event) => {
      setLive((l) => ({ ...l, [event.model]: event }));
      if (event.state !== 'downloading') void refresh();
    }).then((unlisten) => {
      if (live) stop = unlisten;
      else unlisten();
    });
    void refresh();
    return () => {
      live = false;
      stop?.();
    };
  }, [refresh]);

  const act = async (work: () => Promise<unknown>) => {
    setProblem(null);
    try {
      const result = await work();
      if (result && typeof result === 'object' && 'models' in result) setView(result as ModelsView);
      else await refresh();
    } catch (e) {
      setProblem(String(e));
    }
  };

  return (
    <div className="models" data-testid="models">
      <h1>Models</h1>
      <p className="lede">Speech is turned into text on this computer. Download a model once; nothing you say leaves the computer.</p>
      {problem && (
        <p className="problem" role="alert">
          {problem}
        </p>
      )}
      {view &&
        ENGINES.map(({ engine, title, about }) => (
          <section key={engine} className="engine" aria-label={title}>
            <h2 className="section-title">{title}</h2>
            <p className="about">{about}</p>
            <ul className="model-list">
              {view.models
                .filter((m) => m.engine === engine)
                .map((m) => (
                  <Model key={m.id} model={m} live={live[m.id]} act={act} />
                ))}
            </ul>
          </section>
        ))}
      {view && <p className="folder">Kept in {view.folder}</p>}
      {view && <AiSection />}
    </div>
  );
}

function Model({ model: m, live, act }: { model: ModelRow; live?: DownloadEvent; act: (work: () => Promise<unknown>) => Promise<void> }) {
  const [confirming, setConfirming] = useState(false);
  const downloading = m.downloading || live?.state === 'downloading';
  const done = live?.state === 'downloading' ? live.done : m.state === 'partial' ? m.bytes : 0;
  const share = m.size ? Math.min(1, done / m.size) : 0;
  const failed = live?.state === 'failed' && !downloading ? live.message : null;

  let status: string;
  if (downloading) status = `Downloading, ${Math.floor(share * 100)}%`;
  else if (m.state === 'installed') status = m.chosen ? 'In use' : 'Downloaded';
  else if (m.state === 'set_aside') status = 'Failed its check: download it again';
  else if (m.state === 'partial') status = `Paused at ${Math.floor(share * 100)}%`;
  else status = 'Not downloaded';

  return (
    <li className="model" data-chosen={m.chosen && m.state === 'installed'} aria-label={m.label}>
      <div className="model-text">
        <span className="model-name">{m.label}</span>
        <span className="model-note">
          {m.note} {size(m.size)}, {languageReach(m.languages)}.
        </span>
        <span className="model-status" role="status">
          {status}
        </span>
        {downloading && (
          <span className="progress" aria-hidden="true">
            <span style={{ width: `${share * 100}%` }} />
          </span>
        )}
        {failed && <span className="model-problem">{failed}</span>}
      </div>
      <div className="model-actions">
        {downloading ? (
          <button type="button" className="quiet-button" onClick={() => act(() => cancelDownload(m.id))}>
            Cancel
          </button>
        ) : confirming ? (
          <>
            <span className="ask">Delete {size(m.state === 'partial' ? m.bytes : m.size)}?</span>
            <button type="button" className="quiet-button" onClick={() => act(() => deleteModel(m.id)).then(() => setConfirming(false))}>
              Delete
            </button>
            <button type="button" className="quiet-button" onClick={() => setConfirming(false)}>
              Keep
            </button>
          </>
        ) : (
          <>
            {m.state === 'installed' && !m.chosen && (
              <button type="button" className="paper-button" onClick={() => act(() => selectModel(m.id))}>
                Use
              </button>
            )}
            {m.state !== 'installed' && (
              <button type="button" className="paper-button" onClick={() => act(() => downloadModel(m.id))}>
                {m.state === 'partial' ? 'Resume' : 'Download'}
              </button>
            )}
            {(m.state === 'installed' || m.state === 'partial') && (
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

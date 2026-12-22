'use client';

// Speakers in Settings, Transcription (plan AE6, work package 5): the speaker model (download with
// progress, cancel, resume) and "Detect speakers when a recording ends", off until turned on.

import { useCallback, useEffect, useState } from 'react';
import { inApp, problemText } from '@/lib/api';
import { size } from '@/lib/format';
import type { DownloadEvent } from '@/lib/types';
import { cancelSpeakerModel, downloadSpeakerModel, onSpeakerModelDownload, setDetectOnSave, speakerSettings, type SpeakerSettings as View } from '@/lib/whoSpoke';
import { Problem, Setting, Switch } from './parts';
import { SourceLink } from './SourceLink';

export function SpeakerSettings() {
  const [view, setView] = useState<View | null>(null);
  const [live, setLive] = useState<Record<string, DownloadEvent>>({});
  const [problem, setProblem] = useState<string | null>(null);

  const refresh = useCallback(() => speakerSettings().then(setView, (e) => setProblem(problemText(e))), []);

  useEffect(() => {
    if (!inApp()) return;
    let stop: (() => void) | null = null;
    let alive = true;
    onSpeakerModelDownload((e) => {
      setLive((l) => ({ ...l, [e.model]: e }));
      if (e.state !== 'downloading') void refresh();
    }).then((unlisten) => (alive ? (stop = unlisten) : unlisten()));
    void refresh();
    return () => {
      alive = false;
      stop?.();
    };
  }, [refresh]);

  const act = async (work: () => Promise<unknown>) => {
    setProblem(null);
    try {
      await work();
      await refresh();
    } catch (e) {
      setProblem(problemText(e));
    }
  };

  return (
    <>
      <Setting id="speaker-model" label="Speaker model" wide hint="Tells voices apart, so Detect speakers can say who spoke each line. Download it once; it runs on this computer.">
        <div className="models">
          <ul className="model-list" data-testid="speaker-models">
            {view?.models.map((m) => {
              const event = live[m.id];
              const downloading = m.downloading || event?.state === 'downloading';
              const done = event?.state === 'downloading' ? event.done : m.state === 'partial' ? (m.bytes ?? 0) : 0;
              const share = m.size ? Math.min(1, done / m.size) : 0;
              const failed = event?.state === 'failed' && !downloading ? event.message : null;
              let status: string;
              if (downloading) status = `Downloading, ${Math.floor(share * 100)}%`;
              else if (m.state === 'installed') status = 'Downloaded';
              else if (m.state === 'set_aside') status = 'Failed its check: download it again';
              else if (m.state === 'partial') status = `Paused at ${Math.floor(share * 100)}%`;
              else status = 'Not downloaded';
              return (
                <li key={m.id} className="model" aria-label={m.label}>
                  <div className="model-text">
                    <span className="model-name">{m.label}</span>
                    <span className="model-note">
                      {m.note} {size(m.size)}. <SourceLink id={m.id} label={m.label} />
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
                      <button type="button" className="quiet-button" onClick={() => void act(() => cancelSpeakerModel(m.id))}>
                        Cancel
                      </button>
                    ) : (
                      m.state !== 'installed' && (
                        <button type="button" className="settings-button" onClick={() => void act(() => downloadSpeakerModel(m.id))}>
                          {m.state === 'partial' ? 'Resume' : 'Download'}
                        </button>
                      )
                    )}
                  </div>
                </li>
              );
            })}
          </ul>
        </div>
      </Setting>
      <Setting
        id="detect-on-save"
        label="Detect speakers when a recording ends"
        hint="Works out who spoke each line right after a recording is saved, when the speaker model is downloaded. Not for transcript-only recordings or your thoughts."
      >
        <Switch
          on={Boolean(view?.detect_on_save)}
          disabled={!view}
          labelledBy="detect-on-save-label"
          onChange={(on) => void act(() => setDetectOnSave(on))}
        />
      </Setting>
      <Problem text={problem} />
    </>
  );
}

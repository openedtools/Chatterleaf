'use client';

// The window's corner: the one-time word about cloud services, model downloads going on while the
// person is elsewhere, and the daily update check's answer, one above the other.

import { usePathname, useSearchParams } from 'next/navigation';
import { useEffect, useRef, useState } from 'react';
import { answerCloudNotice, cancelDownload, cloudNotice, downloadModel, inApp, onDownload, problemText, speechModels } from '@/lib/api';
import { takeDownload, toastsWanted, toastText, type Toast } from '@/lib/toasts';
import { cancelSpeakerModel, downloadSpeakerModel, onSpeakerModelDownload, speakerSettings } from '@/lib/whoSpoke';
import { UpdateNotice } from './UpdateNotice';

/** Seconds "is ready" stays */
const READY_MS = 8000;

/** Told once to someone who already used a cloud service: what is on, and one click to end it */
function CloudNotice() {
  const path = usePathname();
  const [service, setService] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    if (!inApp() || path !== '/') return;
    let gone = false;
    cloudNotice().then(
      (s) => !gone && setService(s),
      () => {},
    );
    return () => {
      gone = true;
    };
  }, [path]);
  if (!service || path !== '/') return null;
  const answer = (keepOn: boolean) =>
    answerCloudNotice(keepOn).then(
      () => setService(null),
      (e) => setProblem(problemText(e)),
    );
  return (
    <aside className="corner-notice" aria-label="Cloud services are on">
      <p>
        <strong>Cloud services are on.</strong> You already use {service}, so it goes on writing your summaries. It receives the transcript and your notes when you ask. You can
        change this at any time under Settings, Privacy.
      </p>
      {problem && (
        <p className="settings-problem" role="alert">
          {problem}
        </p>
      )}
      <div className="update-notice-actions">
        <button type="button" className="quiet-button" onClick={() => void answer(true)}>
          Keep it on
        </button>
        <button type="button" className="quiet-button" onClick={() => void answer(false)}>
          Turn cloud services off
        </button>
      </div>
    </aside>
  );
}

function Download({ toast: t, label, onHide }: { toast: Toast; label: string; onHide: () => void }) {
  const [problem, setProblem] = useState<string | null>(null);
  const act = (work: Promise<unknown>) => void work.then(() => setProblem(null)).catch((e) => setProblem(problemText(e)));
  const percent = Math.floor(t.share * 100);
  const speech = t.kind === 'speech';
  return (
    <section className="corner-notice" aria-label={`Download: ${label}`}>
      <p>
        <span role="status">{toastText(t, label)}</span>
        {t.state === 'downloading' && <span className="corner-percent">{percent}%</span>}
      </p>
      {t.state === 'downloading' && (
        <span className="progress" role="progressbar" aria-label={`Downloading ${label}`} aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent}>
          <span style={{ width: `${t.share * 100}%` }} />
        </span>
      )}
      {(problem ?? (t.state === 'failed' ? t.message : null)) && <p className="model-problem">{problem ?? t.message}</p>}
      {t.state !== 'ready' && (
        <div className="update-notice-actions">
          {t.state === 'downloading' ? (
            <button type="button" className="quiet-button" onClick={() => act(speech ? cancelDownload(t.model) : cancelSpeakerModel(t.model))}>
              Cancel
            </button>
          ) : (
            <button type="button" className="quiet-button" onClick={() => act(speech ? downloadModel(t.model) : downloadSpeakerModel(t.model))}>
              Try again
            </button>
          )}
          <button type="button" className="quiet-button" onClick={onHide}>
            {t.state === 'downloading' ? 'Hide' : 'Close'}
          </button>
        </div>
      )}
    </section>
  );
}

function Downloads() {
  const path = usePathname();
  const section = useSearchParams().get('section');
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [labels, setLabels] = useState<Record<string, string>>({});
  const asked = useRef(new Set<string>());

  useEffect(() => {
    if (!inApp()) return;
    let gone = false;
    const name = async (kind: Toast['kind'], model: string) => {
      if (asked.current.has(model)) return;
      asked.current.add(model);
      const { models } = kind === 'speech' ? await speechModels() : await speakerSettings();
      const label = models.find((m) => m.id === model)?.label;
      if (label && !gone) setLabels((all) => ({ ...all, [model]: label }));
    };
    const offs = [
      onDownload((e) => {
        void name('speech', e.model).catch(() => {});
        setToasts((all) => takeDownload(all, 'speech', e));
      }),
      onSpeakerModelDownload((e) => {
        void name('speaker', e.model).catch(() => {});
        setToasts((all) => takeDownload(all, 'speaker', e));
      }),
    ];
    return () => {
      gone = true;
      asked.current.clear();
      offs.forEach((off) => void off.then((f) => f()));
    };
  }, []);

  const ready = toasts.filter((t) => t.state === 'ready').length;
  useEffect(() => {
    if (!ready) return;
    const timer = window.setTimeout(() => setToasts((all) => all.filter((t) => t.state !== 'ready')), READY_MS);
    return () => window.clearTimeout(timer);
  }, [ready]);

  if (!toastsWanted(path, section)) return null;
  return toasts
    .filter((t) => !t.hidden)
    .map((t) => (
      <Download
        key={t.model}
        toast={t}
        label={labels[t.model] ?? 'the model'}
        onHide={() => setToasts((all) => (t.state === 'downloading' ? all.map((o) => (o.model === t.model ? { ...o, hidden: true } : o)) : all.filter((o) => o.model !== t.model)))}
      />
    ));
}

export function CornerNotices() {
  return (
    <div className="corner-notices">
      <Downloads />
      <CloudNotice />
      <UpdateNotice />
    </div>
  );
}

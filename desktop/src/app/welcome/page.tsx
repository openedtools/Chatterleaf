'use client';

// The welcome on first run (plan AE5b, redrawn 2026-12-22): Home's paper scene with the window to
// itself. Tap the leaf to begin; the leaf's wave fills as the speech model downloads (the person
// can carry on meanwhile); two slips say what it listens to; then the scene settles into Home,
// where the leaf records. Each step is remembered, so closing the app part way picks up there.

import { useRouter } from 'next/navigation';
import { useEffect, useRef, useState } from 'react';
import { cancelDownload, downloadModel, inApp } from '@/lib/api';
import { size } from '@/lib/format';
import { stillWanted } from '@/lib/look';
import { FIRST_RUN_NOTICE, getOnboarding, setOnboarding } from '@/lib/onboarding';
import { openPrivacySettings, type Access } from '@/lib/recording';
import type { ModelRow } from '@/lib/types';
import { PaperBand, settle, Torn } from '@/components/Paper';
import { useRecorder } from '@/components/Recorder';
import { modelProgress, SpeechModelList, useSpeechModels, type SpeechModelsState } from '@/components/settings/SpeechModels';

const LAST = 3;
const HEADINGS = ['Welcome to Chatterleaf', 'One download, then it works offline', 'What it listens to'];

/** The scene's height at each step; the last step is Home's own */
function heightAt(step: number, windowHeight: number) {
  const share = Math.round(windowHeight * (step === 1 ? 0.54 : 0.4));
  return step === 1 ? Math.min(520, Math.max(240, share)) : Math.min(360, Math.max(200, share));
}

/** The scene's height, moved to a new step in a few still frames, like Home's opening */
function useSceneHeight(step: number) {
  const [height, setHeight] = useState(360);
  const now = useRef(360);
  const placed = useRef(false);
  useEffect(() => {
    const set = (h: number) => {
      now.current = h;
      setHeight(h);
    };
    const fit = () => set(heightAt(step, window.innerHeight));
    window.addEventListener('resize', fit);
    let id = 0;
    if (!placed.current || stillWanted()) fit();
    else {
      const from = now.current;
      const start = performance.now();
      id = window.setInterval(() => {
        const share = settle((performance.now() - start) / 1000, 0, 0.6);
        set(Math.round(from + (heightAt(step, window.innerHeight) - from) * share));
        if (share === 1) window.clearInterval(id);
      }, 1000 / 12);
    }
    placed.current = true;
    return () => {
      window.removeEventListener('resize', fit);
      window.clearInterval(id);
    };
  }, [step]);
  return height;
}

/** The model the welcome shows: one on its way, else the one chosen to transcribe */
function featured({ view, live }: SpeechModelsState): ModelRow | null {
  if (!view) return null;
  return view.models.find((m) => modelProgress(m, live[m.id]).downloading) ?? view.models.find((m) => m.chosen) ?? view.models[0] ?? null;
}

function ModelStep({ models, onNext }: { models: SpeechModelsState; onNext: () => void }) {
  const [all, setAll] = useState(false);
  const m = featured(models);
  const now = m ? modelProgress(m, models.live[m.id]) : null;
  const ready = m?.state === 'installed' && !now?.downloading;
  const percent = Math.floor((now?.share ?? 0) * 100);
  const get = () => m && void models.act(() => downloadModel(m.id));
  let status = 'Looking for the speech model\u2026';
  if (m && now) {
    if (now.downloading) status = `Downloading, ${percent}%`;
    else if (ready) status = 'The speech model is ready.';
    else if (m.state === 'partial') status = `Paused at ${percent}%`;
    else if (m.state === 'set_aside') status = 'The download failed its check. Download it again.';
    else status = `${m.label}, ${size(m.size)}`;
  }
  return (
    <>
      {!all && models.problem && (
        <p className="settings-problem" role="alert">
          {models.problem}
        </p>
      )}
      <p className="welcome-status" role="status">
        {status}
      </p>
      {now?.failed && <p className="model-problem">{now.failed}</p>}
      <div className="welcome-actions">
        {m && !ready && !now?.downloading && (
          <button type="button" className="welcome-go" onClick={get}>
            {now?.failed ? 'Try again' : m.state === 'partial' ? 'Resume' : 'Download'}
          </button>
        )}
        {(ready || now?.downloading) && (
          <button type="button" className="welcome-go" onClick={onNext}>
            {ready ? 'Next' : 'Carry on while it downloads'}
          </button>
        )}
        {m && now?.downloading && (
          <button type="button" className="quiet-button" onClick={() => void models.act(() => cancelDownload(m.id))}>
            Cancel
          </button>
        )}
        {!ready && !now?.downloading && (
          <button type="button" className="quiet-button" onClick={onNext}>
            Later
          </button>
        )}
      </div>
      <button type="button" className="quiet-button" aria-expanded={all} onClick={() => setAll(!all)}>
        {all ? 'Hide the other models' : 'Other languages and models'}
      </button>
      {all && (
        <div className="welcome-models">
          <SpeechModelList {...models} />
        </div>
      )}
    </>
  );
}

function accessText(a: Access, what: string): string {
  if (a === 'granted') return 'Allowed.';
  if (a === 'denied') return `Not allowed. Allow Chatterleaf in System Settings, Privacy & Security, ${what}.`;
  return 'You are asked the first time you record.';
}

function Permissions() {
  const { info, refresh } = useRecorder();
  if (!info) return <p className="rec-hint">Reading the permissions&hellip;</p>;
  const p = info.permissions;
  const denied = p.microphone === 'denied' || (p.system_audio_supported && p.system_audio === 'denied');
  const open = (which: 'microphone' | 'system_audio') => (
    <p>
      <button type="button" className="text-link" onClick={() => void openPrivacySettings(which).catch(() => {})}>
        Open Privacy &amp; Security
      </button>
    </p>
  );
  return (
    <>
      <div className="welcome-slips">
        <Torn tone="sheet" seed={2} label="Microphone">
          <h2>Microphone</h2>
          <p>To hear you and the room. {accessText(p.microphone, 'Microphone')}</p>
          {p.microphone === 'denied' && open('microphone')}
        </Torn>
        {p.system_audio_supported && (
          <Torn tone="slip" seed={5} label="The computer's sound">
            <h2>The computer&apos;s sound</h2>
            <p>To hear the other side of calls. {accessText(p.system_audio, 'Screen & System Audio Recording')}</p>
            {p.system_audio === 'denied' && open('system_audio')}
          </Torn>
        )}
      </div>
      {denied && (
        <button type="button" className="quiet-button" onClick={() => void refresh()}>
          Check again
        </button>
      )}
    </>
  );
}

export default function Welcome() {
  const router = useRouter();
  const [step, setStep] = useState(1);
  const height = useSceneHeight(step);
  const models = useSpeechModels();
  const heading = useRef<HTMLHeadingElement>(null);
  const moved = useRef(false);
  useEffect(() => {
    if (inApp()) getOnboarding().then((o) => setStep(Math.min(Math.max(o.step, 1), LAST)), () => {});
  }, []);
  // A step's heading takes the focus, so the keyboard and screen readers start there
  useEffect(() => {
    if (moved.current) heading.current?.focus();
  }, [step]);
  const go = (next: number) => {
    moved.current = true;
    setStep(next);
    void setOnboarding(next, false).catch(() => {});
  };
  const finish = async () => {
    await setOnboarding(4, true).catch(() => {});
    router.push('/');
  };
  const m = featured(models);
  const now = m ? modelProgress(m, models.live[m.id]) : null;
  // The leaf's wave: whole at first, then as much as is downloaded
  const progress = step === 1 || !m || !now ? undefined : m.state === 'installed' && !now.downloading ? 1 : now.share;
  return (
    <article className="welcome" data-testid="welcome" data-step={step}>
      <div className="welcome-main">
        <h1 ref={heading} tabIndex={-1}>
          {HEADINGS[step - 1]}
        </h1>
        <p className="welcome-line">
          {step === 1 && 'It writes down your meetings, here on this computer. Nothing leaves it unless you choose a cloud service.'}
          {step === 2 && 'The speech model turns talk into text on this computer. Watch the leaf fill as it arrives.'}
          {step === 3 && 'Only while you record, and never otherwise.'}
        </p>
        <div className="welcome-scene">
          <PaperBand height={height} leaf={step === 1 ? 190 : 170} onLeaf={step === 1 ? () => go(2) : undefined} leafLabel="Begin" progress={progress} />
        </div>
        <div className="welcome-under">
          {step === 1 && (
            <>
              <p className="home-hint">Tap the leaf to begin</p>
              <p className="welcome-notice">{FIRST_RUN_NOTICE}</p>
            </>
          )}
          {step === 2 && <ModelStep models={models} onNext={() => go(3)} />}
          {step === 3 && (
            <>
              <Permissions />
              {now?.downloading && (
                <p className="rec-hint" role="status">
                  The speech model is still downloading, {Math.floor(now.share * 100)}%.
                </p>
              )}
              <button type="button" className="welcome-go" onClick={() => void finish()}>
                Start using Chatterleaf
              </button>
            </>
          )}
        </div>
      </div>
      <div className="welcome-foot">
        <span>
          {step > 1 && (
            <button type="button" className="quiet-button" onClick={() => go(step - 1)}>
              Back
            </button>
          )}
        </span>
        <p className="welcome-steps" role="img" aria-label={`Step ${step} of ${LAST}`}>
          {[1, 2, 3].map((n) => (
            <span key={n} data-on={n === step || undefined} />
          ))}
        </p>
        <span>
          {step < LAST && (
            <button type="button" className="quiet-button" onClick={() => void finish()}>
              Skip the welcome
            </button>
          )}
        </span>
      </div>
    </article>
  );
}

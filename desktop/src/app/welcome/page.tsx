'use client';

// The welcome on first run (plan AE5b): what the app does, a speech model to download (the person
// can carry on while it downloads), and the Mac's permissions, then Home. Each step is
// remembered, so closing the app part way picks up where it was.

import { useRouter } from 'next/navigation';
import { useEffect, useState } from 'react';
import { inApp } from '@/lib/api';
import { getOnboarding, setOnboarding } from '@/lib/onboarding';
import { openPrivacySettings, type Access } from '@/lib/recording';
import { LeafMark } from '@/components/Paper';
import { useRecorder } from '@/components/Recorder';
import { SpeechModels } from '@/components/settings/SpeechModels';

const LAST = 3;

function accessText(a: Access, what: string): string {
  if (a === 'granted') return 'Allowed.';
  if (a === 'denied') return `Not allowed. Allow Chatterleaf in System Settings, Privacy & Security, ${what}.`;
  return 'The Mac asks the first time you record.';
}

function Permissions() {
  const { info, refresh } = useRecorder();
  if (!info) return <p className="rec-hint">Reading the permissions&hellip;</p>;
  const p = info.permissions;
  return (
    <div className="welcome-permissions">
      <div className="welcome-permission" role="group" aria-label="Microphone">
        <h3>Microphone</h3>
        <p>To hear you and the room. {accessText(p.microphone, 'Microphone')}</p>
        {p.microphone === 'denied' && (
          <button type="button" className="text-link" onClick={() => void openPrivacySettings('microphone').catch(() => {})}>
            Open Privacy &amp; Security
          </button>
        )}
      </div>
      {p.system_audio_supported && (
        <div className="welcome-permission" role="group" aria-label="The computer's sound">
          <h3>The computer&apos;s sound</h3>
          <p>For the other side of calls. {accessText(p.system_audio, 'Screen & System Audio Recording')}</p>
          {p.system_audio === 'denied' && (
            <button type="button" className="text-link" onClick={() => void openPrivacySettings('system_audio').catch(() => {})}>
              Open Privacy &amp; Security
            </button>
          )}
        </div>
      )}
      <button type="button" className="text-link" onClick={() => void refresh()}>
        Recheck
      </button>
    </div>
  );
}

export default function Welcome() {
  const router = useRouter();
  const [step, setStep] = useState(1);
  useEffect(() => {
    if (inApp()) getOnboarding().then((o) => setStep(Math.min(Math.max(o.step, 1), LAST)), () => {});
  }, []);
  const go = (next: number) => {
    setStep(next);
    void setOnboarding(next, false).catch(() => {});
  };
  const finish = async () => {
    await setOnboarding(4, true).catch(() => {});
    router.push('/');
  };
  return (
    <article className="welcome" data-testid="welcome">
      <p className="welcome-steps" aria-label={`Step ${step} of ${LAST}`}>
        {[1, 2, 3].map((n) => (
          <span key={n} data-on={n <= step || undefined} />
        ))}
      </p>
      {step === 1 && (
        <section aria-labelledby="welcome-1">
          <LeafMark size={72} />
          <h1 id="welcome-1">Record. Transcribe. Summarise. All on your device.</h1>
          <p>Chatterleaf writes down what is said in your meetings, on this computer. Nothing leaves it unless you choose a cloud service in Settings.</p>
          <div className="welcome-actions">
            <button type="button" className="settings-button" onClick={() => go(2)}>
              Get started
            </button>
          </div>
        </section>
      )}
      {step === 2 && (
        <section aria-labelledby="welcome-2">
          <h1 id="welcome-2">A speech model</h1>
          <p>It turns speech into text on this computer. Download one once. You can carry on while it downloads.</p>
          <SpeechModels />
          <div className="welcome-actions">
            <button type="button" className="quiet-button" onClick={() => go(1)}>
              Back
            </button>
            <button type="button" className="settings-button" onClick={() => go(3)}>
              Next
            </button>
          </div>
        </section>
      )}
      {step === 3 && (
        <section aria-labelledby="welcome-3">
          <h1 id="welcome-3">What the Mac asks you</h1>
          <p>Chatterleaf records only while you press record.</p>
          <Permissions />
          <div className="welcome-actions">
            <button type="button" className="quiet-button" onClick={() => go(2)}>
              Back
            </button>
            <button type="button" className="settings-button" onClick={() => void finish()}>
              Start using Chatterleaf
            </button>
          </div>
        </section>
      )}
      <p className="welcome-skip">
        <button type="button" className="text-link" onClick={() => void finish()}>
          Skip the welcome
        </button>
      </p>
    </article>
  );
}

'use client';

// Settings, Privacy: one sentence saying what leaves the computer (each part opens the setting
// behind it), the cloud switch (turning it on asks first, right here), how long recordings keep
// their audio (with applying it to the recordings already kept, counted first), recordings held
// back for a yes, and the recording reminder.

import { useState } from 'react';
import { aiSetCloud, retentionApply, retentionConfirm, retentionPreview, retentionTrustClock, setRetention } from '@/lib/api';
import { size } from '@/lib/format';
import { privacySentence, RETENTION_CHOICES } from '@/lib/settings';
import type { AiView, ApplyPreview, RetentionChoice, RetentionView } from '@/lib/types';
import { Choices, Problem, Setting, Switch } from './parts';

export function PrivacySentence({ ai, retention, goTo }: { ai: AiView | null; retention: RetentionView | null; goTo: (setting: string) => void }) {
  const provider = ai?.providers.find((p) => p.id === ai.provider) ?? null;
  const parts = privacySentence({
    provider: ai?.provider ?? null,
    providerLabel: provider?.label ?? null,
    providerCloud: provider?.cloud ?? false,
    allowCloud: ai?.allow_cloud ?? false,
    retention: retention?.setting ?? null,
  });
  return (
    <p className="privacy-sentence" data-testid="privacy-sentence">
      {parts.map((p, i) =>
        p.setting ? (
          <button key={i} type="button" className="sentence-link" onClick={() => goTo(p.setting!)}>
            {p.text}
          </button>
        ) : (
          <span key={i}>{p.text}</span>
        ),
      )}
    </p>
  );
}

export function PrivacySection({
  ai,
  actAi,
  retention,
  setRetentionView,
  reminder,
  setReminder,
}: {
  ai: AiView | null;
  actAi: (work: () => Promise<AiView>) => Promise<void>;
  retention: RetentionView | null;
  setRetentionView: (v: RetentionView) => void;
  reminder: boolean;
  setReminder: (on: boolean) => void;
}) {
  const [asking, setAsking] = useState(false);
  const [preview, setPreview] = useState<ApplyPreview | null>(null);
  const [problem, setProblem] = useState<string | null>(null);

  const run = async (work: () => Promise<RetentionView>) => {
    setProblem(null);
    try {
      setRetentionView(await work());
    } catch (e) {
      setProblem(String(e));
    }
  };

  const choose = (value: string) => {
    setPreview(null);
    void run(() => setRetention(value as RetentionChoice));
  };

  const askApply = async () => {
    if (!retention) return;
    setProblem(null);
    try {
      setPreview(await retentionPreview(retention.setting));
    } catch (e) {
      setProblem(String(e));
    }
  };

  const current = RETENTION_CHOICES.find((c) => c.value === retention?.setting);

  return (
    <>
      <Setting id="cloud" label="Send to cloud services" hint="Off: summaries, names and Ask use only models on this computer.">
        <Switch
          on={ai?.allow_cloud ?? false}
          disabled={!ai}
          labelledBy="cloud-label"
          onChange={(on) => {
            if (on) setAsking(true);
            else {
              setAsking(false);
              void actAi(() => aiSetCloud(false));
            }
          }}
        />
      </Setting>
      {asking && (
        <div className="settings-ask" role="group" aria-label="Allow cloud services?">
          <p>
            When you ask for a summary, a name or an answer with a cloud model, the meeting&apos;s transcript and your notes go to that company. Nothing is sent until you
            choose one and ask.
          </p>
          <div className="buttons">
            <button
              type="button"
              className="settings-button"
              onClick={() => {
                setAsking(false);
                void actAi(() => aiSetCloud(true));
              }}
            >
              Allow
            </button>
            <button type="button" className="quiet-button" onClick={() => setAsking(false)}>
              Keep off
            </button>
          </div>
        </div>
      )}

      <Setting id="retention" label="Keep recordings" wide hint="Only the audio is deleted. Transcripts, summaries and notes stay. For recordings made from now on.">
        <Choices name="retention" labelledBy="retention-label" value={retention?.setting ?? null} onChange={choose} options={RETENTION_CHOICES.map(({ value, label, hint }) => ({ value, label, hint }))} />
        {retention && (
          <div className="retention-more">
            {!preview ? (
              <button type="button" className="text-link" onClick={() => void askApply()}>
                Keep the recordings I already have {current?.short} too
              </button>
            ) : (
              <div className="settings-ask" role="group" aria-label="Apply to the recordings you have?">
                <p>
                  {preview.recordings === 0
                    ? 'No recordings have their audio now, so there is nothing to change.'
                    : `${preview.recordings} recording${preview.recordings === 1 ? '' : 's'} with audio (${size(preview.bytes)}) would keep it ${current?.short}.`}
                  {preview.due_now > 0 && ` ${preview.due_now} of them ${preview.due_now === 1 ? 'is' : 'are'} already older than that: their audio is deleted within the hour.`}
                </p>
                <div className="buttons">
                  {preview.recordings > 0 && (
                    <button
                      type="button"
                      className="settings-button"
                      onClick={() => {
                        setPreview(null);
                        void run(() => retentionApply(retention.setting));
                      }}
                    >
                      Apply
                    </button>
                  )}
                  <button type="button" className="quiet-button" onClick={() => setPreview(null)}>
                    {preview.recordings > 0 ? 'Not now' : 'Close'}
                  </button>
                </div>
              </div>
            )}
          </div>
        )}
      </Setting>
      {retention && retention.held.length > 0 && (
        <div className="settings-ask" role="group" aria-label="Recordings waiting for a yes">
          <p>
            {retention.held.length} recordings reached their time at once, so their audio waits for your yes: {retention.held.map(([, title]) => title).join(', ')}.
          </p>
          <div className="buttons">
            <button type="button" className="settings-button" onClick={() => void run(retentionConfirm)}>
              Delete their audio
            </button>
            <button type="button" className="quiet-button" onClick={() => choose('keep')}>
              Keep all recordings
            </button>
          </div>
        </div>
      )}
      {retention?.clock_went_back && (
        <div className="settings-ask" role="group" aria-label="Deleting is paused">
          <p>Deleting audio is paused: this computer&apos;s clock went back. Check the date and time first.</p>
          <div className="buttons">
            <button type="button" className="settings-button" onClick={() => void run(retentionTrustClock)}>
              The date and time are right
            </button>
          </div>
        </div>
      )}
      <Problem text={problem} />

      <Setting id="reminder" label="Remind me to tell people" hint="A short note when a recording starts: let everyone know they are being recorded.">
        <Switch on={reminder} onChange={setReminder} labelledBy="reminder-label" />
      </Setting>
    </>
  );
}

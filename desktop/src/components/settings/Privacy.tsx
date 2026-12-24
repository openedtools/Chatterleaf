'use client';

// Settings, Privacy: one sentence saying what leaves the computer (each part opens the setting
// behind it), the cloud switch (turning it on asks first, right here), how long recordings keep
// their audio (with applying it to the recordings already kept, counted first), recordings held
// back for a yes, and the recording reminder.

import { useState } from 'react';
import { aiSetCloud, retentionApply, retentionConfirm, retentionKeepHeld, retentionPreview, retentionTrustClock, setRetention } from '@/lib/api';
import { size } from '@/lib/format';
import { FIRST_RUN_NOTICE } from '@/lib/onboarding';
import { privacySentence, RETENTION_CHOICES } from '@/lib/settings';
import { sendsSound } from '@/lib/speechPrices';
import type { AiView, ApplyPreview, RetentionChoice, RetentionView, SpeechServiceView } from '@/lib/types';
import { DeletingWords, StorageSettings } from './Storage';
import { Choices, Problem, Setting, Switch } from './parts';

export function PrivacySentence({
  ai,
  retention,
  unread,
  service,
  goTo,
}: {
  ai: AiView | null;
  retention: RetentionView | null;
  unread: boolean;
  service: SpeechServiceView | null;
  goTo: (setting: string) => void;
}) {
  // Nothing is said until both are read: a guess could reassure wrongly
  if (!unread && (!ai || !retention)) return null;
  const provider = ai?.providers.find((p) => p.id === ai.provider) ?? null;
  const endpoint = ai?.provider === 'ollama' ? ai.ollama_endpoint : ai?.provider === 'custom-openai' ? (ai.custom?.endpoint ?? null) : null;
  const parts = privacySentence({
    provider: ai?.provider ?? null,
    providerLabel: provider?.label ?? null,
    providerCloud: provider?.cloud ?? false,
    allowCloud: ai?.allow_cloud ?? false,
    retention: retention?.setting ?? null,
    endpoint,
    loaded: !unread && !!ai && !!retention,
    soundTo: sendsSound(service && ai ? { ...service, allow_cloud: ai.allow_cloud } : null) ? 'Soniox' : null,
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
  /** Also the recordings marked to keep their audio (the library cannot tell why they were) */
  const [includeKept, setIncludeKept] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  /** Audio is being deleted: this waits for a clean-up already going, so the page says so */
  const [working, setWorking] = useState(false);

  const deleteAudio = async (work: () => Promise<RetentionView>) => {
    setWorking(true);
    await run(work);
    setWorking(false);
  };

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

  const askApply = async (withKept = false) => {
    if (!retention) return;
    setProblem(null);
    setIncludeKept(withKept);
    try {
      setPreview(await retentionPreview(retention.setting, withKept));
    } catch (e) {
      setProblem(String(e));
    }
  };

  const current = RETENTION_CHOICES.find((c) => c.value === retention?.setting);

  return (
    <>
      <Setting id="cloud" label="Send to cloud services" hint="Off: transcription, summaries, names and Ask use only models on this computer.">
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
            choose one and ask. If you choose Soniox under Transcription, the sound of your live recordings goes there too.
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

      <Setting id="retention" label="Keep recordings" wide hint="Only the audio is deleted. Transcripts, summaries and notes stay. Audio not yet turned into text is kept until it is. For recordings made from now on.">
        <Choices name="retention" labelledBy="retention-label" value={retention?.setting ?? null} onChange={choose} options={RETENTION_CHOICES.map(({ value, label, hint }) => ({ value, label, hint, disabled: working }))} />
        {retention && <DeletingWords setting={retention.setting} />}
        {retention && (
          <div className="retention-more">
            {!preview ? (
              <button type="button" className="text-link" disabled={working} onClick={() => void askApply()}>
                Keep the recordings I already have {current?.short} too
              </button>
            ) : (
              <div className="settings-ask" role="group" aria-label="Apply to the recordings you have?">
                <p>
                  {preview.recordings === 0
                    ? 'No recordings would change, so there is nothing to apply.'
                    : `${preview.recordings} recording${preview.recordings === 1 ? '' : 's'} with audio (${size(preview.bytes)}) would keep it ${current?.short}.`}
                  {preview.due_now > 0 &&
                    ` ${preview.due_now === 1 ? 'This one is' : `These ${preview.due_now} are`} already older than that, so ${preview.due_now === 1 ? 'its' : 'their'} audio goes to the Bin straight away: ${preview.due.map(([, title]) => title).join(', ')}.`}
                </p>
                {preview.kept > 0 && (
                  <label className="settings-check">
                    <input type="checkbox" checked={includeKept} onChange={(e) => void askApply(e.target.checked)} />
                    Include the {preview.kept} recording{preview.kept === 1 ? '' : 's'} marked to keep {preview.kept === 1 ? 'its' : 'their'} audio (ones with no transcript always keep it)
                  </label>
                )}
                <div className="buttons">
                  {preview.recordings > 0 && (
                    <button
                      type="button"
                      className="settings-button"
                      onClick={() => {
                        setPreview(null);
                        void deleteAudio(() => retentionApply(retention.setting, includeKept));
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
            {retention.held.length} recordings reached their time at once, so their audio waits for your yes: {retention.held.map(([, title]) => title).join(', ')}. A yes moves it to the Bin.
          </p>
          <div className="buttons">
            <button type="button" className="settings-button" disabled={working} onClick={() => void deleteAudio(retentionConfirm)}>
              Delete their audio
            </button>
            <button type="button" className="quiet-button" disabled={working} onClick={() => void run(retentionKeepHeld)}>
              Keep these recordings
            </button>
          </div>
        </div>
      )}
      {retention?.earlier_app_open && (
        <p className="settings-note">The earlier Chatterleaf app is open, so no audio is deleted until it closes.</p>
      )}
      {(retention?.clock_went_back || retention?.clock_jumped) && (
        <div className="settings-ask" role="group" aria-label="Deleting is paused">
          <p>
            Deleting audio is paused: this computer&apos;s clock {retention.clock_went_back ? 'went back' : 'jumped ahead by more than a day'}. Check the date and time
            first.
          </p>
          <div className="buttons">
            <button type="button" className="settings-button" onClick={() => void run(retentionTrustClock)}>
              The date and time are right
            </button>
          </div>
        </div>
      )}
      <div role="status">
        {working && <p className="settings-note">Working on it. If a clean-up of recordings is already going, this waits for it, up to a minute.</p>}
      </div>
      <Problem text={problem} />
      <StorageSettings retention={retention} />

      <Setting id="reminder" label="Remind me to tell people" hint="A short note when a recording starts: let everyone know they are being recorded.">
        <Switch on={reminder} onChange={setReminder} labelledBy="reminder-label" />
      </Setting>
      <Setting id="first-run" label="What Chatterleaf is for" wide hint="The notice from the first start.">
        <p className="first-run-notice">{FIRST_RUN_NOTICE}</p>
      </Setting>
    </>
  );
}

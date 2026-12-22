'use client';

// Settings added in plan AE5b: Transcript only and where recordings are saved (Recording), and
// the language meetings are held in (Transcription).

import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { inApp, problemText } from '@/lib/api';
import { setKeepModelReady, setLivePreview } from '@/lib/recording';
import { useRecorder } from '../Recorder';
import { LanguageChoice, TRANSCRIPT_ONLY_NOTE } from '../RecordChoices';
import { Problem, Setting, Switch } from './parts';

type Place = { path: string; default: boolean; cloud: string | null; test_build: boolean; missing?: boolean };
type Picked = { path: string; cloud: string | null };

export function RecordingMore() {
  const { info, setTranscriptOnly, busy, refresh } = useRecorder();
  const [place, setPlace] = useState<Place | null>(null);
  const [asking, setAsking] = useState<Picked | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    if (inApp()) invoke<Place>('recordings_folder').then(setPlace, (e) => setProblem(problemText(e)));
  }, []);
  const set = async (path: string | null) => {
    setProblem(null);
    setAsking(null);
    try {
      setPlace(await invoke<Place>('recordings_folder_set', { path }));
    } catch (e) {
      setProblem(problemText(e));
    }
  };
  const pick = async () => {
    setProblem(null);
    try {
      const picked = await invoke<Picked | null>('recordings_folder_pick');
      if (!picked) return;
      if (picked.cloud) setAsking(picked);
      else await set(picked.path);
    } catch (e) {
      setProblem(problemText(e));
    }
  };
  return (
    <>
      <Setting id="transcript-only" label="Transcript only: do not save audio" hint={TRANSCRIPT_ONLY_NOTE}>
        <Switch on={Boolean(info?.transcript_only)} disabled={busy || !info} onChange={(on) => void setTranscriptOnly(on)} labelledBy="transcript-only-label" />
      </Setting>
      <Setting id="live-preview" label="Show words as they are spoken" hint="Lighter words appear about once a second and are replaced by each finished line. Applies from the next recording.">
        <Switch
          on={Boolean(info?.live_preview)}
          disabled={!info}
          onChange={(on) =>
            void setLivePreview(on)
              .then(refresh)
              .catch((e) => setProblem(problemText(e)))
          }
          labelledBy="live-preview-label"
        />
      </Setting>
      <Setting
        id="keep-model-ready"
        label="Keep the speech model ready"
        hint="Recordings are transcribed from the first words. Parakeet stays loaded while Chatterleaf is open, using about 1 GB of memory; turn this off on a computer with 8 GB or less."
      >
        <Switch
          on={info?.keep_model_ready !== false}
          disabled={!info}
          onChange={(on) =>
            void setKeepModelReady(on)
              .then(refresh)
              .catch((e) => setProblem(problemText(e)))
          }
          labelledBy="keep-model-ready-label"
        />
      </Setting>
      <Setting
        id="save-folder"
        label="Save recordings in"
        wide
        hint={
          place?.test_build
            ? 'This is a test build: it always records into its own test library, whatever is chosen here.'
            : 'Recordings made before stay where they are.'
        }
      >
        {place && (
          <span className="path" title={place.path}>
            {place.default ? `Chatterleaf's own folder (${place.path})` : place.path}
          </span>
        )}
        <button type="button" className="quiet-button" disabled={busy} onClick={() => void pick()}>
          Choose a folder
        </button>
        {place && !place.default && (
          <button type="button" className="quiet-button" disabled={busy} onClick={() => void set(null)}>
            Use Chatterleaf&apos;s own folder
          </button>
        )}
      </Setting>
      {place?.missing && !asking && (
        <p className="settings-problem" role="status">
          This folder is not available now. Until it is back, recordings are saved in Chatterleaf&apos;s own folder.
        </p>
      )}
      {place?.cloud && !asking && <p className="settings-problem">This folder is synced by {place.cloud}, so recordings saved in it are uploaded there.</p>}
      {asking && (
        <div className="side-ask settings-ask" role="group" aria-label={`This folder is synced by ${asking.cloud}`}>
          <p>
            <strong>This folder is synced by {asking.cloud}.</strong> Recordings saved in {asking.path} would be uploaded to {asking.cloud}. Meeting audio is private, so a
            folder that stays on this computer is safer. Use this folder anyway?
          </p>
          <div className="buttons">
            <button type="button" className="settings-button" onClick={() => void set(asking.path)}>
              Use this folder
            </button>
            <button type="button" className="quiet-button" onClick={() => setAsking(null)}>
              Keep the current one
            </button>
          </div>
        </div>
      )}
      <Problem text={problem} />
    </>
  );
}

export function LanguageSetting() {
  return (
    <Setting id="meeting-language" label="Language of your meetings" hint="Whisper models are told it; Parakeet finds the language by itself. Also offered on Home before you record.">
      <LanguageChoice />
    </Setting>
  );
}

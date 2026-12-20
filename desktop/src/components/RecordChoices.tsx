'use client';

// The quieter choices under the leaf on Home (plan AE5b): Record my thoughts and Recording
// options as text links, "Transcript only: do not save audio" (remembered), the language the
// meeting is held in, and a missing permission said plainly with the way to fix it.

import Link from 'next/link';
import { useEffect, useId, useState } from 'react';
import { inApp, speechModels } from '@/lib/api';
import { AUTO, LANGUAGES, languageAdvice, languageForEngine, readLanguage, writeLanguage } from '@/lib/languages';
import { openPrivacySettings, type StartOptions } from '@/lib/recording';
import type { ModelsView } from '@/lib/types';
import { useRecorder } from './Recorder';

export const TRANSCRIPT_ONLY_NOTE =
  "Transcript only saves no audio file. Whether you need people's consent depends on where you and they are, and it does not change with this setting.";

/** The options for a recording started now, from the remembered choices */
export async function recordOptions(transcriptOnly: boolean, kind: 'thoughts' | null = null): Promise<StartOptions> {
  let engine: 'parakeet' | 'whisper' = 'parakeet';
  try {
    engine = (await speechModels()).engine;
  } catch {
    // Automatic, as for Parakeet
  }
  return { language: languageForEngine(readLanguage(), engine), transcript_only: transcriptOnly, kind };
}

function useModels(): ModelsView | null {
  const [view, setView] = useState<ModelsView | null>(null);
  useEffect(() => {
    if (inApp()) speechModels().then(setView, () => setView(null));
  }, []);
  return view;
}

export function LanguageChoice() {
  const view = useModels();
  const id = useId();
  const [code, setCode] = useState(AUTO);
  useEffect(() => setCode(readLanguage()), []);
  const chosen = view?.models.find((m) => m.chosen);
  const advice = view ? languageAdvice(code, view.engine, chosen?.languages ?? null) : null;
  return (
    <div className="language-choice">
      <label htmlFor={id}>Language</label>
      <select
        id={id}
        value={code}
        onChange={(e) => {
          setCode(e.target.value);
          writeLanguage(e.target.value);
        }}
      >
        <option value={AUTO}>Automatic</option>
        {LANGUAGES.map((l) => (
          <option key={l.code} value={l.code}>
            {l.name}
          </option>
        ))}
      </select>
      {advice && <p className="rec-hint">{advice}</p>}
    </div>
  );
}

export function TranscriptOnlyChoice() {
  const { info, setTranscriptOnly, busy } = useRecorder();
  if (!info) return null;
  return (
    <div className="transcript-only">
      <label className="sys-choice">
        <input type="checkbox" checked={Boolean(info.transcript_only)} disabled={busy} onChange={(e) => void setTranscriptOnly(e.target.checked)} />
        Transcript only: do not save audio
      </label>
      {info.transcript_only && <p className="rec-hint">{TRANSCRIPT_ONLY_NOTE}</p>}
    </div>
  );
}

/** A permission the Mac has not given, with the way to give it and a Recheck */
export function PermissionWarning() {
  const { info, refresh } = useRecorder();
  if (!info) return null;
  const mic = info.permissions.microphone === 'denied';
  const sys = info.system_audio && info.permissions.system_audio_supported && info.permissions.system_audio === 'denied';
  if (!mic && !sys) return null;
  return (
    <div className="permission-warning" role="status">
      {mic && <p>Chatterleaf may not use the microphone, so it cannot record. Allow it in System Settings, Privacy &amp; Security, Microphone.</p>}
      {sys && <p>The Mac does not let Chatterleaf record the computer&apos;s sound, so only the microphone is recorded. Allow it under Privacy &amp; Security, Screen &amp; System Audio Recording.</p>}
      <p className="permission-actions">
        <button type="button" className="text-link" onClick={() => void openPrivacySettings(mic ? 'microphone' : 'system_audio').catch(() => {})}>
          Open Privacy &amp; Security
        </button>
        <button type="button" className="text-link" onClick={() => void refresh()}>
          Recheck
        </button>
      </p>
    </div>
  );
}

/** Text links under the leaf: Record my thoughts, and the recording options in Settings */
export function RecordLinks({ onThoughts, onImport, onNotes, busy }: { onThoughts: () => void; onImport?: () => void; onNotes?: () => void; busy: boolean }) {
  return (
    <p className="home-links">
      {/* AE6: a meeting with notes only, recorded into later */}
      {onNotes && (
        <button type="button" className="text-link" onClick={onNotes}>
          New meeting
        </button>
      )}
      <button type="button" className="text-link" onClick={onThoughts} disabled={busy}>
        Record my thoughts
      </button>
      {onImport && (
        <button type="button" className="text-link" onClick={onImport}>
          Import a recording
        </button>
      )}
      <Link className="text-link" href="/settings/?section=recording">
        Recording options
      </Link>
    </p>
  );
}

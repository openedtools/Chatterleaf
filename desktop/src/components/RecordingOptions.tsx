'use client';

// The microphone (remembered), whether the computer's sound is recorded, and notes about
// permissions, in plain words. Used on Home and on the recording screen.

import { useId } from 'react';
import { openPrivacySettings } from '@/lib/recording';
import { useRecorder } from './Recorder';

export function MicrophoneChoice({ during = false }: { during?: boolean }) {
  const { info, live, chooseMicrophone, busy } = useRecorder();
  const id = useId();
  if (!info) return null;
  const current = during ? (live?.microphone ?? info.microphone) : info.microphone;
  const names = info.microphones.map((m) => m.name);
  const value = current && names.includes(current) ? current : '';
  const defaultName = info.microphones.find((m) => m.default)?.name;
  return (
    <div className="mic-choice">
      <label htmlFor={id}>Microphone</label>
      <select id={id} value={value} disabled={busy} onChange={(e) => void chooseMicrophone(e.target.value || null)}>
        <option value="">{defaultName ? `The Mac's default (${defaultName})` : "The computer's default"}</option>
        {info.microphones.map((m) => (
          <option key={m.name} value={m.name}>
            {m.name}
          </option>
        ))}
        {current && !names.includes(current) && <option value={current}>{current} (not connected)</option>}
      </select>
    </div>
  );
}

export function SystemAudioChoice() {
  const { info, setSystemAudio, busy } = useRecorder();
  if (!info) return null;
  if (!info.permissions.system_audio_supported) {
    return <p className="rec-hint">This Mac records the microphone only: recording the computer's sound needs macOS 14.6 or later.</p>;
  }
  return (
    <label className="sys-choice">
      <input type="checkbox" checked={info.system_audio} disabled={busy} onChange={(e) => void setSystemAudio(e.target.checked)} />
      Also record the computer's sound (the other side of calls)
    </label>
  );
}

/** A problem said plainly, with the way to fix it when it is a permission */
export function RecordingNote({ text }: { text: string }) {
  const microphone = /Privacy & Security, Microphone/.test(text);
  const system = /Screen & System Audio Recording/.test(text);
  return (
    <p className="rec-problem" role="status">
      {text}
      {(microphone || system) && (
        <>
          {' '}
          <button type="button" className="text-link" onClick={() => void openPrivacySettings(microphone ? 'microphone' : 'system_audio').catch(() => {})}>
            Open Privacy &amp; Security
          </button>
        </>
      )}
    </p>
  );
}

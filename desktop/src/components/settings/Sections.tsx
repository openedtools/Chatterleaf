'use client';

// The plainer settings sections: Recording, Transcription, Library and About. Connections has
// its own file (Connections.tsx).

import { useEffect, useState } from 'react';
import { aboutTexts, checkForUpdate, showFolder, type AboutTexts } from '@/lib/api';
import { checkWords, markChecked, readAutoCheck, writeAutoCheck } from '@/lib/updates';
import { InstallButton, ReleaseNotes } from '../UpdateNotice';
import { LiveService } from './LiveService';
import type { SpeechServiceView } from '@/lib/types';
import { CONFIDENCE_KEY, readFlag, writeFlag } from '@/lib/settings';
import type { Preferences, UpdateCheck } from '@/lib/types';
import { useRecorder } from '../Recorder';
import { Problem, Setting, Switch } from './parts';
import { SpeechModels } from './SpeechModels';
import { SoundCheck } from './SoundCheck';
import { LanguageSetting, RecordingMore } from './RecordingMore';
import { SpeakerSettings } from './SpeakerSettings';

export function RecordingSection() {
  const { info, chooseMicrophone, setSystemAudio, busy, live } = useRecorder();
  if (!info) return <p className="settings-wait">Reading the microphones&hellip;</p>;
  const names = info.microphones.map((m) => m.name);
  const current = live?.microphone ?? info.microphone;
  const value = current && names.includes(current) ? current : '';
  const fallback = info.microphones.find((m) => m.default)?.name;
  return (
    <>
      <Setting id="microphone" label="Microphone" hint="The microphone to record from. Remembered for next time.">
        <select aria-labelledby="microphone-label" value={value} disabled={busy} onChange={(e) => void chooseMicrophone(e.target.value || null)}>
          <option value="">{fallback ? `The default (${fallback})` : "The computer's default"}</option>
          {info.microphones.map((m) => (
            <option key={m.name} value={m.name}>
              {m.name}
            </option>
          ))}
          {current && !names.includes(current) && <option value={current}>{current} (not connected)</option>}
        </select>
      </Setting>
      <Setting
        id="system-audio"
        label="Also record the computer's sound"
        hint={info.permissions.system_audio_supported ? 'The other side of calls, or a video playing on this computer.' : 'Needs macOS 14.6 or later. This Mac records the microphone only.'}
      >
        <Switch on={info.system_audio && info.permissions.system_audio_supported} disabled={busy || !info.permissions.system_audio_supported} onChange={(on) => void setSystemAudio(on)} labelledBy="system-audio-label" />
      </Setting>
      <SoundCheck />
      <RecordingMore />
    </>
  );
}

export function TranscriptionSection({ allowCloud, goTo, onService }: { allowCloud: boolean; goTo: (setting: string) => void; onService: (view: SpeechServiceView) => void }) {
  const [dots, setDots] = useState(true);
  useEffect(() => setDots(readFlag(CONFIDENCE_KEY, true)), []);
  return (
    <>
      <Setting id="speech-model" label="Speech model" wide hint="Turns speech into text on this computer. Download one once; it then works offline.">
        <SpeechModels />
      </Setting>
      <LiveService allowCloud={allowCloud} goTo={goTo} onChosen={onService} />
      <Setting id="confidence-dots" label="Show unsure words" hint="A small dot beside a line the model was unsure of, while recording.">
        <Switch
          on={dots}
          labelledBy="confidence-dots-label"
          onChange={(on) => {
            setDots(on);
            writeFlag(CONFIDENCE_KEY, on);
          }}
        />
      </Setting>
      <LanguageSetting />
      {/* AE6 package 5 */}
      <SpeakerSettings />
    </>
  );
}

const finder = () => (typeof navigator !== 'undefined' && /Win/.test(navigator.platform) ? 'Show in Explorer' : 'Show in Finder');

export function LibrarySection({ prefs }: { prefs: Preferences | null }) {
  const [problem, setProblem] = useState<string | null>(null);
  if (!prefs) return null;
  const rows: { id: string; label: string; hint: string; path: string; which: 'recordings' | 'models' | 'library' }[] = [
    { id: 'recordings-folder', label: 'Recordings', hint: 'Audio and transcripts, one folder per meeting.', path: prefs.recordings_folder, which: 'recordings' },
    { id: 'models-folder', label: 'Speech models', hint: 'Downloaded once, shared with the earlier app.', path: prefs.models_folder, which: 'models' },
    { id: 'library-file', label: 'Meeting library', hint: 'Titles, summaries, notes and people, in one file.', path: prefs.library_file, which: 'library' },
  ];
  return (
    <>
      {rows.map((r) => (
        <Setting key={r.id} id={r.id} label={r.label} hint={r.hint}>
          <span className="path" title={r.path}>
            {r.path}
          </span>
          <button
            type="button"
            className="quiet-button"
            onClick={() => {
              setProblem(null);
              showFolder(r.which).catch((e) => setProblem(String(e)));
            }}
          >
            {finder()}
          </button>
        </Setting>
      ))}
      <Problem text={problem} />
    </>
  );
}

export function AboutSection({ prefs }: { prefs: Preferences | null }) {
  const [checking, setChecking] = useState(false);
  const [answer, setAnswer] = useState<UpdateCheck | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [daily, setDaily] = useState(false);
  const [texts, setTexts] = useState<AboutTexts | null>(null);
  const [open, setOpen] = useState<'licence' | 'notices' | null>(null);
  useEffect(() => setDaily(readAutoCheck()), []);
  const check = async () => {
    setChecking(true);
    setProblem(null);
    setAnswer(null);
    try {
      markChecked(Date.now());
      setAnswer(await checkForUpdate());
    } catch (e) {
      setProblem(String(e));
    } finally {
      setChecking(false);
    }
  };
  const show = async (which: 'licence' | 'notices') => {
    if (open === which) return setOpen(null);
    try {
      setTexts(texts ?? (await aboutTexts()));
      setOpen(which);
    } catch (e) {
      setProblem(String(e));
    }
  };
  return (
    <>
      <Setting id="version" label="Version" hint="The version of Chatterleaf on this computer.">
        <span className="value">Chatterleaf {prefs?.version ?? ''}</span>
      </Setting>
      <Setting id="updates" label="Updates" hint="Asks for a newer version only when you press the button. Nothing is installed until you choose.">
        <button type="button" className="quiet-button" disabled={checking} onClick={() => void check()}>
          {checking ? 'Checking\u2026' : 'Check for updates'}
        </button>
        <span className="value" role="status">
          {answer && checkWords(answer.available)}
        </span>
        {answer?.available && <InstallButton version={answer.available} />}
        {answer && <ReleaseNotes answer={answer} />}
      </Setting>
      <Setting id="daily-check" label="Check once a day" hint="Off unless you turn it on. Then Chatterleaf asks once a day, when it starts, and tells you if there is a newer version.">
        <Switch
          on={daily}
          labelledBy="daily-check-label"
          onChange={(on) => {
            writeAutoCheck(on);
            setDaily(on);
          }}
        />
      </Setting>
      <Problem text={problem} />
      <Setting id="licence" label="Licence" hint="Free software: you may read, change and share it.">
        <span className="value">GNU Affero General Public License 3.0</span>
        <button type="button" className="quiet-button" aria-expanded={open === 'licence'} aria-controls="about-text" onClick={() => void show('licence')}>
          {open === 'licence' ? 'Hide the licence' : 'Read the licence'}
        </button>
      </Setting>
      <Setting id="notices" label="Third-party notices" hint="The software and models Chatterleaf uses, and the open-source project parts of it came from, with their licences.">
        <button type="button" className="quiet-button" aria-expanded={open === 'notices'} aria-controls="about-text" onClick={() => void show('notices')}>
          {open === 'notices' ? 'Hide the notices' : 'Read the notices'}
        </button>
      </Setting>
      {open && texts && (
        <pre className="about-text" id="about-text" tabIndex={0} role="region" aria-label={open === 'licence' ? 'Licence' : 'Third-party notices'} data-testid="about-text">
          {open === 'licence' ? texts.licence : texts.notices}
        </pre>
      )}
    </>
  );
}

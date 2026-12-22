'use client';

// Parity: the language of the recording going on, changed from the live transcript. Whisper is
// told it from the next words on; Parakeet finds the language by itself, so there it only says so.

import { useEffect, useId, useState } from 'react';
import { inApp, problemText, speechModels } from '@/lib/api';
import { AUTO, LANGUAGES } from '@/lib/languages';
import { setRecordingLanguage } from '@/lib/parity-recording';

export function LiveLanguage({ now, disabled }: { now: string | null; disabled: boolean }) {
  const id = useId();
  const [engine, setEngine] = useState<'parakeet' | 'whisper' | null>(null);
  const [code, setCode] = useState(now ?? AUTO);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    if (inApp()) speechModels().then((v) => setEngine(v.engine), () => setEngine(null));
  }, []);
  if (!engine) return null;
  if (engine === 'parakeet') return <span className="live-language">Language: found automatically</span>;
  const choose = async (next: string) => {
    const before = code;
    setCode(next);
    setProblem(null);
    try {
      await setRecordingLanguage(next === AUTO ? null : next);
    } catch (e) {
      setCode(before);
      setProblem(problemText(e));
    }
  };
  return (
    <span className="live-language">
      <label htmlFor={id}>Language</label>
      <select id={id} value={code} disabled={disabled} title="From the next words on, for this recording" onChange={(e) => void choose(e.target.value)}>
        <option value={AUTO}>Automatic</option>
        {LANGUAGES.map((l) => (
          <option key={l.code} value={l.code}>
            {l.name}
          </option>
        ))}
      </select>
      {problem && <span role="alert">{problem}</span>}
    </span>
  );
}

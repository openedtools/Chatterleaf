'use client';

// Parity: which output's sound is recorded, and a sound check: how loud the chosen devices are
// right now. The devices are open only between "Check the sound" and "Stop", a minute at most.

import { useEffect, useRef, useState } from 'react';
import { problemText } from '@/lib/api';
import { filled, levelsStart, levelsStop, levelWords, onLevels, setOutput, type Reading } from '@/lib/parity-recording';
import { useRecorder } from '../Recorder';
import { Problem, Setting } from './parts';

function Level({ label, peak }: { label: string; peak: number | null }) {
  const now = filled(peak);
  return (
    <div className="level">
      <span className="level-name">{label}</span>
      <span className="level-line" role="meter" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={now} aria-valuetext={levelWords(peak)}>
        <span style={{ width: `${now}%` }} />
      </span>
      <span className="level-word" aria-hidden="true">
        {levelWords(peak)}
      </span>
    </div>
  );
}

export function SoundCheck() {
  const { info, live, busy, refresh } = useRecorder();
  const [reading, setReading] = useState<Reading | null>(null);
  const [going, setGoing] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const on = useRef(false);

  useEffect(() => {
    const stop = onLevels((r) => {
      if (!on.current) return;
      if (r.ended) {
        on.current = false;
        setGoing(false);
        setReading(null);
      } else setReading(r);
    });
    return () => {
      void stop.then((f) => f());
      // Leaving the page lets go of the devices
      if (on.current) void levelsStop().catch(() => {});
      on.current = false;
    };
  }, []);

  const start = async () => {
    setProblem(null);
    setGoing(true);
    try {
      await levelsStart();
      on.current = true;
    } catch (e) {
      setGoing(false);
      setProblem(problemText(e));
    }
  };
  const stop = async () => {
    on.current = false;
    setGoing(false);
    setReading(null);
    await levelsStop().catch(() => {});
  };

  // Another device chosen meanwhile: the check goes on with that one
  const devices = `${info?.microphone}|${info?.output}|${info?.system_audio}`;
  const before = useRef(devices);
  useEffect(() => {
    if (before.current === devices) return;
    before.current = devices;
    if (on.current) {
      on.current = false;
      void start();
    }
  }, [devices]);

  if (!info) return null;
  const outputs = info.outputs ?? [];
  const chosen = info.output ?? null;
  const known = outputs.some((o) => o.name === chosen);
  const fallback = outputs.find((o) => o.default)?.name;
  const system = info.system_audio && info.permissions.system_audio_supported;
  return (
    <>
      {outputs.length > 0 && system && (
        <Setting id="output" label="Which speakers or headphones" hint="Where the other side of a call plays. Applies from the next recording.">
          <select
            aria-labelledby="output-label"
            value={chosen ?? ''}
            disabled={busy}
            onChange={(e) =>
              void setOutput(e.target.value || null)
                .then(refresh)
                .catch((x) => setProblem(problemText(x)))
            }
          >
            <option value="">{fallback ? `The default (${fallback})` : "The computer's default"}</option>
            {outputs.map((o) => (
              <option key={o.name} value={o.name}>
                {o.name}
              </option>
            ))}
            {chosen && !known && <option value={chosen}>{chosen} (not connected)</option>}
          </select>
        </Setting>
      )}
      <Setting id="sound-check" label="Check the sound" hint="Say something, or play something, and see the line move. Nothing is recorded.">
        {live ? (
          <span className="value">A recording is going.</span>
        ) : (
          <button type="button" className="text-link" onClick={() => void (going ? stop() : start())}>
            {going ? 'Stop' : 'Listen'}
          </button>
        )}
        {going && !live && (
          <div className="levels">
            <Level label="Microphone" peak={reading?.microphone ?? null} />
            {system && <Level label="The computer's sound" peak={reading?.system ?? null} />}
          </div>
        )}
      </Setting>
      <Problem text={problem} />
    </>
  );
}

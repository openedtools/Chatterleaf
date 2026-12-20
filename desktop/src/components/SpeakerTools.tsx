'use client';

// More for one speaker of a meeting (plan AE5b), under the name being typed: who they sound like
// (from voices remembered in other meetings), "Same person as" another speaker to merge them,
// and taking the speaker away (their lines keep their words). AE6 package 5 adds "This is really
// two people", which tells two voices apart in the speaker's lines from the saved audio.

import { useEffect, useState } from 'react';
import { mergeSpeakers, removeSpeaker, soundsLike, type SoundsLike } from '@/lib/speakers';
import { problemText } from '@/lib/api';
import { numbered, twoPeople } from '@/lib/whoSpoke';

export function SpeakerTools({
  meetingId,
  speakerKey,
  others,
  named,
  onName,
  onChanged,
}: {
  meetingId: string;
  speakerKey: string;
  /** The meeting's other speakers: key and how they are called */
  others: [string, string][];
  /** The speaker has a name already (no suggestions then) */
  named: boolean;
  /** Takes a suggested name */
  onName: (name: string) => void;
  /** The speakers changed: the meeting is read again */
  onChanged: () => void;
}) {
  const [like, setLike] = useState<SoundsLike[]>([]);
  const [removing, setRemoving] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [splitting, setSplitting] = useState(false);
  useEffect(() => {
    if (named) return;
    let live = true;
    soundsLike(meetingId)
      .then((all) => live && setLike(all.filter((s) => s.speaker_key === speakerKey)))
      .catch(() => live && setLike([]));
    return () => {
      live = false;
    };
  }, [meetingId, speakerKey, named]);

  const act = async (work: () => Promise<void>) => {
    try {
      await work();
      setProblem(null);
      onChanged();
    } catch (e) {
      setProblem(String(e));
    }
  };

  return (
    <div className="speaker-tools">
      {like.length > 0 && (
        <p className="sounds-like" aria-label="Sounds like">
          Sounds like{' '}
          {like.map((s, i) => (
            <span key={s.person_id}>
              {i > 0 && ', '}
              <button type="button" className="text-link" title={`Remembered from ${s.meetings === 1 ? 'one meeting' : `${s.meetings} meetings`}`} onClick={() => onName(s.name)}>
                {s.name}
              </button>
              <span className="model-note"> ({s.strength})</span>
            </span>
          ))}
        </p>
      )}
      {others.length > 0 && (
        <label className="speaker-merge">
          Same person as{' '}
          <select value="" onChange={(e) => e.target.value && void act(() => mergeSpeakers(meetingId, speakerKey, e.target.value))}>
            <option value="">Choose a speaker</option>
            {others.map(([key, label]) => (
              <option key={key} value={key}>
                {label}
              </option>
            ))}
          </select>
        </label>
      )}
      {numbered(speakerKey) && (
        <button
          type="button"
          className="quiet-button"
          disabled={splitting}
          onClick={() => {
            setSplitting(true);
            setProblem(null);
            twoPeople(meetingId, speakerKey)
              .then(() => onChanged(), (e) => setProblem(problemText(e)))
              .finally(() => setSplitting(false));
          }}
        >
          {splitting ? 'Listening to their lines\u2026' : 'This is really two people'}
        </button>
      )}
      {removing ? (
        <span className="speaker-remove" role="group" aria-label="Remove this speaker">
          Their lines keep their words, with no speaker.{' '}
          <button type="button" className="quiet-button" onClick={() => void act(() => removeSpeaker(meetingId, speakerKey))}>
            Remove
          </button>
          <button type="button" className="quiet-button" onClick={() => setRemoving(false)}>
            Keep
          </button>
        </span>
      ) : (
        <button type="button" className="quiet-button" onClick={() => setRemoving(true)}>
          Remove speaker
        </button>
      )}
      {problem && (
        <span className="summary-problem" role="alert">
          {problem}
        </span>
      )}
    </div>
  );
}

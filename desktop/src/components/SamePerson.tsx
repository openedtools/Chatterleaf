'use client';

// "Same person as": choosing someone only asks. Joining two speakers or people cannot be undone, and
// on some computers an arrow key on the closed list already chooses.

import { useState } from 'react';

type Props = {
  /** Who goes */
  name: string;
  /** Who they can be joined to: [key, name] */
  others: [string, string][];
  /** The list's first line */
  prompt: string;
  onJoin: (key: string) => void;
};

export function SamePerson({ name, others, prompt, onJoin }: Props) {
  const [chosen, setChosen] = useState('');
  const into = others.find(([key]) => key === chosen);
  return (
    <>
      <label className="speaker-merge">
        Same person as{' '}
        <select value={into ? chosen : ''} onChange={(e) => setChosen(e.target.value)}>
          <option value="">{prompt}</option>
          {others.map(([key, label]) => (
            <option key={key} value={key}>
              {label}
            </option>
          ))}
        </select>
      </label>
      {into && (
        <span className="speaker-remove" role="group" aria-label="Join them">
          Everything of {name} becomes {into[1]}. This cannot be undone.{' '}
          <button
            type="button"
            className="quiet-button"
            onClick={() => {
              setChosen('');
              onJoin(into[0]);
            }}
          >
            Join them
          </button>
          <button type="button" className="quiet-button" onClick={() => setChosen('')}>
            Keep apart
          </button>
        </span>
      )}
    </>
  );
}

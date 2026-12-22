'use client';

// Parity: the pictures a note's `[image ...]` lines stand for, shown under the text.

import { useEffect, useState } from 'react';
import { notePicture, pictureLines } from '@/lib/parity-recording';

function Picture({ meetingId, line, onRemove }: { meetingId: string; line: string; onRemove?: () => void }) {
  /** undefined while it is read, null when its file is not there */
  const [src, setSrc] = useState<string | null | undefined>(undefined);
  useEffect(() => {
    let gone = false;
    notePicture(meetingId, line).then(
      (s) => !gone && setSrc(s),
      () => !gone && setSrc(null),
    );
    return () => {
      gone = true;
    };
  }, [meetingId, line]);
  const name = line.slice(1, -1);
  return (
    <figure className="note-picture">
      {/* eslint-disable-next-line @next/next/no-img-element */}
      {src && <img src={src} alt={`Picture in the notes, ${name}`} />}
      {src === null && <p className="notes-hint">This picture&apos;s file is not on this computer.</p>}
      <figcaption>
        {name}
        {onRemove && (
          <button type="button" className="text-link" aria-label={`Remove ${name}`} onClick={onRemove}>
            Remove
          </button>
        )}
      </figcaption>
    </figure>
  );
}

export function NotePictures({ meetingId, text, onRemove }: { meetingId: string; text: string; onRemove?: (line: string) => void }) {
  const lines = pictureLines(text);
  if (!lines.length) return null;
  return (
    <div className="note-pictures">
      {lines.map((l) => (
        <Picture key={l} meetingId={meetingId} line={l} onRemove={onRemove && (() => onRemove(l))} />
      ))}
    </div>
  );
}

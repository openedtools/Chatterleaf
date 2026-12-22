// The dot beside a live line the speech model was unsure of (Settings, Transcription, "Show
// unsure words"). Its words are read aloud and shown on hover, so the colour is never all there is.

import { unsure } from '@/lib/recording';

export function UnsureDot({ confidence }: { confidence: number | null | undefined }) {
  const u = unsure(confidence);
  if (!u) return null;
  return (
    <>
      {' '}
      <span className="unsure-dot" data-level={u.level} role="img" aria-label={u.words} title={u.words} />
    </>
  );
}

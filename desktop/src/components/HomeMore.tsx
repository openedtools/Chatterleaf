'use client';

// Parity: two quiet offers on Home. Recording more onto the latest recording, and joining a
// library found in iCloud Drive, saying what joining does before anything changes.

import { useEffect, useState } from 'react';
import { inApp, problemText } from '@/lib/api';
import { syncPreview, syncStatus, syncTurnOn, type SyncPreview } from '@/lib/connections';
import { latestRecording, OFFER_KEY, offered, offerWords, type Latest } from '@/lib/parity-recording';

export function ContinueLatest({ onContinue, busy }: { onContinue: (id: string) => void; busy: boolean }) {
  const [latest, setLatest] = useState<Latest | null>(null);
  useEffect(() => {
    if (inApp()) latestRecording().then(setLatest, () => setLatest(null));
  }, []);
  if (!latest) return null;
  return (
    <p className="continue-latest">
      <button type="button" className="text-link" disabled={busy} onClick={() => onContinue(latest.id)}>
        Record more onto {latest.title}
      </button>
    </p>
  );
}

export function LibraryOffer({ onJoined }: { onJoined: () => void }) {
  const [offer, setOffer] = useState<{ folder: string; preview: SyncPreview } | null>(null);
  const [busy, setBusy] = useState(false);
  const [joined, setJoined] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    if (!inApp()) return;
    let gone = false;
    void (async () => {
      const folder = offered(await syncStatus(), localStorage.getItem(OFFER_KEY));
      if (!folder) return;
      const preview = await syncPreview(folder);
      // Nothing is offered for a folder with no library in it, or one still on its way
      if (!gone && preview.found && !preview.downloading) setOffer({ folder, preview });
    })().catch(() => {});
    return () => {
      gone = true;
    };
  }, []);
  if (joined) {
    return (
      <p className="rec-hint" role="status">
        Joined. The meetings from your other devices arrive in a moment.
      </p>
    );
  }
  if (!offer) return null;
  const join = async () => {
    setBusy(true);
    setProblem(null);
    try {
      await syncTurnOn(offer.folder);
      setJoined(true);
      onJoined();
    } catch (e) {
      setProblem(problemText(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <section className="library-offer" aria-label="Your library in iCloud Drive">
      <p>
        <strong>
          {offer.preview.leaves_current
            ? 'Your iPhone or iPad now syncs with iCloud, and this computer still uses another folder.'
            : 'Your other devices share a Chatterleaf library in iCloud Drive.'}
        </strong>{' '}
        {offerWords(offer.preview)} A safety copy is made first{offer.preview.leaves_current ? ', meetings you deleted on this computer are deleted there too, and the folder used until now stays as it is' : ''}. What you share is
        copied to Apple&rsquo;s iCloud; audio never is.
      </p>
      <p className="offer-actions">
        <button type="button" className="text-link" disabled={busy} onClick={() => void join()}>
          {busy ? 'Joining\u2026' : 'Join this library'}
        </button>
        <button
          type="button"
          className="text-link"
          disabled={busy}
          onClick={() => {
            localStorage.setItem(OFFER_KEY, offer.folder);
            setOffer(null);
          }}
        >
          Not now
        </button>
      </p>
      {problem && (
        <p className="rec-problem" role="alert">
          {problem}
        </p>
      )}
    </section>
  );
}

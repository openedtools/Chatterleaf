'use client';

import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { describePreview, type VaultPreview, type VaultStatus } from '@/lib/vault';
import { findLibrary, joinLibrary } from '@/lib/joinLibrary';

const DISMISSED = 'quire_library_offer_dismissed';

/** On the home page: the library from the other devices is here, ready to join (F-SYNC-11). */
export function LibraryOffer() {
  const [offer, setOffer] = useState<{ folder: string; preview: VaultPreview } | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let gone = false;
    (async () => {
      const status = await invoke<VaultStatus | null>('api_vault_status').catch(() => null);
      // Someone who turned sync off, or said Not now, is not asked again
      if (!status?.suggested_folder || status.folder || localStorage.getItem(DISMISSED)) return;
      const preview = await findLibrary(status);
      if (!gone && preview) setOffer({ folder: status.suggested_folder, preview });
    })();
    return () => { gone = true; };
  }, []);

  if (!offer) return null;

  const join = async () => {
    setBusy(true);
    if (await joinLibrary(offer.folder)) setOffer(null);
    setBusy(false);
  };
  const notNow = () => {
    localStorage.setItem(DISMISSED, '1');
    setOffer(null);
    toast('You can join later in Settings, under Sync.');
  };

  return (
    <section aria-labelledby="library-offer" className="mx-auto -mt-24 mb-6 max-w-lg rounded-card border border-accent bg-accent-tint px-4 py-3 text-left text-sm text-ink">
      <h2 id="library-offer" className="font-semibold">Found your Chatterleaf library in iCloud Drive</h2>
      <p className="mt-1">{describePreview(offer.preview).replaceAll('\n', ' ')}</p>
      <div className="mt-3 flex gap-2">
        <button type="button" disabled={busy} onClick={join} className="min-h-9 rounded-control border border-accent-strong bg-accent-strong px-4 text-on-accent hover:opacity-90 disabled:opacity-60">Join</button>
        <button type="button" disabled={busy} onClick={notNow} className="min-h-9 rounded-control border border-line-strong bg-surface px-4 text-ink hover:bg-surface-hover disabled:opacity-60">Not now</button>
      </div>
    </section>
  );
}

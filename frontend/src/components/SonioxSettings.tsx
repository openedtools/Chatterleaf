'use client';

import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { ExternalLink } from 'lucide-react';
import { toast } from 'sonner';
import { Button } from './ui/button';
import { Input } from './ui/input';
import { Label } from './ui/label';
import { checkedDate, PRICES } from '@/lib/cloudPrices';

export const SONIOX_MODEL = 'stt-rt-v6';

interface TranscriptionService {
  name: string;
  liveHr: number | null;
  fileHr: number | null;
  speakers: string;
  training: string;
  url: string;
  inQuire?: boolean;
}

const SERVICES = (PRICES as unknown as { transcription: { services: TranscriptionService[] } }).transcription.services;

const money = (n: number | null) => (n == null ? 'Not offered' : `$${n.toFixed(2)}`);

/**
 * Live transcription with Soniox (plan Q3): the key, the switch to it, and a price sheet of
 * speech-to-text services for comparison. Only Soniox is built into Chatterleaf.
 */
export function SonioxSettings({
  cloudAllowed,
  active,
  onUse,
}: {
  cloudAllowed: boolean;
  active: boolean;
  onUse: () => Promise<void>;
}) {
  const [hasKey, setHasKey] = useState(false);
  const [key, setKey] = useState('');
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    invoke<boolean>('api_soniox_key_saved').then(setHasKey).catch(() => setHasKey(false));
  }, []);

  const saveKey = async () => {
    setBusy(true);
    try {
      await invoke('api_soniox_save_key', { key });
      setKey('');
      setHasKey(true);
      toast.success('Soniox key saved in this computer’s credential store');
    } catch (e) {
      toast.error('Could not save the key', { description: String(e) });
    } finally {
      setBusy(false);
    }
  };

  const removeKey = async () => {
    try {
      await invoke('api_soniox_remove_key');
      setHasKey(false);
      toast.success('Soniox key removed');
    } catch (e) {
      toast.error('Could not remove the key', { description: String(e) });
    }
  };

  const use = async () => {
    setBusy(true);
    try {
      await onUse();
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="mt-4 space-y-4" data-testid="soniox-settings">
      <div className="space-y-1 text-sm text-ink">
        <p>
          Soniox sends the recording&apos;s speech to Soniox while you talk, so words and speakers appear as people
          speak. Budget about $0.12 for each hour of meeting: silence is not sent, but Soniox may count the whole
          time the connection is open. Soniox says it does not store live audio or its text, or train its models on them.
        </p>
        <p className="text-ink-muted">
          The audio is still recorded on this computer. If Soniox cannot be reached, the meeting is transcribed here
          with Parakeet instead.
        </p>
      </div>

      {!cloudAllowed && (
        <p role="status" className="text-sm text-ink">
          Turn on &quot;Allow sending data to cloud services&quot; in Settings, Privacy, to use Soniox.
        </p>
      )}

      <div>
        <Label htmlFor="soniox-key">Soniox API key</Label>
        <div className="mt-1 flex gap-2">
          <Input
            id="soniox-key"
            type="password"
            value={key}
            onChange={(e) => setKey(e.target.value)}
            placeholder={hasKey ? 'A key is saved. Type a new one to replace it' : 'Paste your Soniox key'}
            disabled={!cloudAllowed}
          />
          <Button type="button" onClick={saveKey} disabled={!cloudAllowed || busy || !key.trim()}>
            Save key
          </Button>
          {hasKey && (
            <Button type="button" variant="outline" onClick={removeKey}>
              Remove key
            </Button>
          )}
        </div>
        <p className="mt-1 text-xs text-ink-muted">Kept in this computer&apos;s credential store, never shown again.</p>
      </div>

      <div className="flex items-center gap-3">
        <Button type="button" onClick={use} disabled={!cloudAllowed || !hasKey || busy || active}>
          {active ? (cloudAllowed ? 'Soniox is in use' : 'Soniox is chosen; recordings use Parakeet until cloud services are on') : 'Use Soniox for new recordings'}
        </Button>
        <button
          type="button"
          onClick={() => invoke('open_external_url', { url: 'https://soniox.com/pricing' }).catch(() => {})}
          className="inline-flex min-h-6 items-center gap-1 text-sm text-accent-strong underline underline-offset-2"
        >
          Soniox&apos;s prices
          <ExternalLink className="h-3 w-3" aria-hidden="true" />
        </button>
      </div>

      <details className="text-sm">
        <summary className="cursor-pointer text-ink">Compare speech-to-text services</summary>
        <p className="mt-2 text-xs text-ink-muted">
          Per hour of audio, prices checked {checkedDate()}. Only Soniox is built into Chatterleaf; the others are for
          comparison.
        </p>
        <div className="mt-2 overflow-x-auto">
          <table className="w-full text-left text-xs">
            <thead>
              <tr className="text-ink-muted">
                <th scope="col" className="py-1 pr-2 font-medium">Service</th>
                <th scope="col" className="py-1 pr-2 font-medium">Live</th>
                <th scope="col" className="py-1 pr-2 font-medium">From a file</th>
                <th scope="col" className="py-1 pr-2 font-medium">Speaker labels</th>
                <th scope="col" className="py-1 font-medium">Trains on your audio</th>
              </tr>
            </thead>
            <tbody>
              {SERVICES.map((s) => (
                <tr key={s.name} className="border-t border-line text-ink">
                  <td className="py-1 pr-2">
                    <button
                      type="button"
                      onClick={() => invoke('open_external_url', { url: s.url }).catch(() => {})}
                      className="inline-flex min-h-6 items-center gap-1 text-left underline underline-offset-2"
                      aria-label={`Open the prices of ${s.name}`}
                    >
                      {s.name}
                    </button>
                    {s.inQuire && <span className="ml-1 text-ink-muted">(in Chatterleaf)</span>}
                  </td>
                  <td className="py-1 pr-2">{money(s.liveHr)}</td>
                  <td className="py-1 pr-2">{money(s.fileHr)}</td>
                  <td className="py-1 pr-2">{s.speakers}</td>
                  <td className="py-1">{s.training}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </details>
    </div>
  );
}

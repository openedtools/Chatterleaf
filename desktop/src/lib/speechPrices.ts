// The price sheet of speech services (Settings, Transcription), from speech-prices.json, and what
// Soniox still needs before it is used.

import sheet from './speech-prices.json';
import type { SpeechServiceView } from './types';

export const PRICES_CHECKED = new Date(`${sheet.checked}T12:00:00Z`).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC' });

const dollars = (n: number | null) => (n === null ? 'No' : `$${n.toFixed(2)}`);

export const priceRows = () => sheet.services.map((s) => ({ ...s, live: dollars(s.live), file: dollars(s.file) }));

/** Why a chosen Soniox is not used yet, or null */
export function serviceNeeds(v: SpeechServiceView): string | null {
  if (v.chosen !== 'soniox') return null;
  if (!v.allow_cloud) return 'Cloud services are off, so recordings are transcribed on this computer.';
  if (!v.has_key) return 'No key is saved yet, so recordings are transcribed on this computer.';
  return null;
}

/** Soniox is chosen and can be used: live sound goes to it */
export const sendsSound = (v: SpeechServiceView | null) => !!v && v.chosen === 'soniox' && v.allow_cloud && v.has_key;

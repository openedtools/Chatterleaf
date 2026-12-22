'use client';

// Once a recording is saved (parity): a summary by itself when "Summarise when a recording ends"
// is on, otherwise only a name. The core does it and keeps a list of the recordings waiting; this
// window holds the choices, so it asks when told of one, and when it opens (the window may have
// been closed while recording). Each recording is handed out once, whoever asks.

import { useEffect } from 'react';
import { afterRecordings, inApp, onRecordingKept, onSummary } from '@/lib/api';
import { readFlag } from '@/lib/settings';
import { defaultLanguage } from '@/lib/summaryLanguage';
import { say } from './Handoff';

/** The earlier app's name for the setting */
export const AUTO_SUMMARY_KEY = 'isAutoSummary';

export function AfterRecording() {
  useEffect(() => {
    if (!inApp()) return;
    const mine = new Set<string>();
    const ask = () =>
      afterRecordings(readFlag(AUTO_SUMMARY_KEY, false), defaultLanguage())
        .then((ids) => ids.forEach((id) => mine.add(id)))
        .catch(() => {});
    const stops = [
      onRecordingKept(() => void ask()),
      // Nobody pressed a button for this one, so a failure is said wherever the person is; on the
      // meeting's own page it is said there
      onSummary((e) => {
        if (e.state !== 'failed' || !mine.delete(e.meeting_id)) return;
        if (new URLSearchParams(window.location.search).get('id') !== e.meeting_id) say(`The recording has no summary yet. ${e.message ?? ''}`.trim());
      }),
    ];
    void ask();
    return () => stops.forEach((s) => void s.then((un) => un()).catch(() => {}));
  }, []);
  return null;
}

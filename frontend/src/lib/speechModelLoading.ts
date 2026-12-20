/**
 * The speech model getting ready while a recording runs (owner report 2026-12-19, as on the
 * iPhone, plan PAD10). The first recording after launch or an update starts at once and the
 * model loads alongside it; speech waits and is transcribed once the model is ready.
 */
import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

export const SPEECH_MODEL_LOADING_NOTE =
  'Getting ready to transcribe. The first time after an update this can take a minute. Recording goes on meanwhile, and your words appear once it is ready.';

/** True while the recording's speech model is still loading. */
export function useSpeechModelLoading(isRecording: boolean): boolean {
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    if (!isRecording) {
      setLoading(false);
      return;
    }
    let cancelled = false;
    const offs: Array<() => void> = [];
    const keep = (off: () => void) => (cancelled ? off() : offs.push(off));
    // Once an event has come, it is newer than any answer to the question below
    let heard = false;
    const set = (on: boolean) => {
      if (!cancelled) setLoading(on);
    };
    const hear = (on: boolean) => {
      heard = true;
      set(on);
    };
    Promise.all([
      listen('speech-model-loading', () => hear(true)).then(keep),
      listen('speech-model-ready', () => hear(false)).then(keep),
    ])
      // The note may have started before this screen listened: ask once
      .then(() => invoke<boolean>('api_speech_model_loading'))
      .then((on) => {
        if (on && !heard) set(true);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
      offs.forEach((off) => off());
    };
  }, [isRecording]);

  return loading;
}

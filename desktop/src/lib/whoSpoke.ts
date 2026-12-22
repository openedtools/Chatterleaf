// Speakers found from a meeting's saved audio (plan AE6, work package 5): the commands in
// desktop/src-tauri/src/who_spoke/commands.rs.

import { useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { DownloadEvent } from './types';
import { inApp } from './api';

export const VOICES = 'speaker-voices';

export type SpeakerModel = {
  id: string;
  label: string;
  note: string;
  size: number;
  state: 'installed' | 'partial' | 'set_aside' | 'missing';
  /** Bytes on disk, for a download that can resume */
  bytes?: number;
  downloading: boolean;
};

export type DetectionStep = 'reading' | 'listening' | 'measuring' | 'grouping';

export type DetectionProgress = { meeting_id: string; step: DetectionStep; done: number; total: number };

export type DetectionView = {
  models: SpeakerModel[];
  /** Why speakers cannot be detected in this meeting, if so */
  reason: string | null;
  has_speakers: boolean;
  /** The detection running now, in any meeting */
  running: DetectionProgress | null;
  detect_on_save: boolean;
};

export type Detected = { speakers: number; lines_labeled: number; lines_total: number };

export const detectionView = (meetingId: string) => invoke<DetectionView>('speaker_detection', { meetingId });
export type SpeakerSettings = { models: SpeakerModel[]; detect_on_save: boolean };

export const speakerSettings = () => invoke<SpeakerSettings>('speaker_models');
export const downloadSpeakerModel = (model: string) => invoke<void>('speaker_model_download', { model });
export const cancelSpeakerModel = (model: string) => invoke<void>('speaker_model_cancel', { model });
/** `people` null estimates the number */
export const detectSpeakers = (meetingId: string, people: number | null, remember: boolean) => invoke<Detected>('speakers_detect', { meetingId, people, remember });
export const stopDetecting = () => invoke<void>('speakers_detect_stop');
/** The new speaker's key and how many lines moved to them */
export const twoPeople = (meetingId: string, key: string) => invoke<{ new_key: string; moved: number }>('speaker_two_people', { meetingId, key });
export const setDetectOnSave = (on: boolean) => invoke<void>('speakers_set_detect_on_save', { on });

export async function onSpeakerModelDownload(handler: (event: DownloadEvent) => void): Promise<() => void> {
  return listen<DownloadEvent>('speaker-model-download', (e) => handler(e.payload));
}

export async function onDetectionProgress(handler: (progress: DetectionProgress) => void): Promise<() => void> {
  return listen<DetectionProgress>('speaker-detection', (e) => handler(e.payload));
}

/** Runs `then` when a detection changed this meeting's speakers (also one after a recording) */
export function useSpeakersDetected(meetingId: string, then: () => void) {
  useEffect(() => {
    if (!inApp()) return;
    let stop: (() => void) | null = null;
    let live = true;
    listen<string>('speakers-detected', (e) => {
      if (e.payload === meetingId) then();
    }).then((unlisten) => {
      if (live) stop = unlisten;
      else unlisten();
    });
    return () => {
      live = false;
      stop?.();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [meetingId]);
}

/** What the progress bar says */
export function stepText(p: DetectionProgress | null): string {
  if (!p) return 'Starting\u2026';
  switch (p.step) {
    case 'reading':
      return 'Reading the recording\u2026';
    case 'listening':
      return `Following who speaks when, ${p.done}%`;
    case 'measuring':
      return `Listening to the voices, line ${p.done} of ${p.total}`;
    case 'grouping':
      return 'Grouping voices\u2026';
  }
}

/** Share done, 0 to 1, or null when there is no count */
export function stepShare(p: DetectionProgress | null): number | null {
  if (!p || !p.total) return null;
  return Math.min(1, p.done / p.total);
}

/** "Found 2 speakers across 14 lines." */
export function foundText(d: Detected): string {
  const who = d.speakers === 1 ? 'one speaker' : `${d.speakers} speakers`;
  const lines = d.lines_labeled === 1 ? 'one line' : `${d.lines_labeled} lines`;
  const rest = d.lines_total > d.lines_labeled ? ` ${d.lines_total - d.lines_labeled} without times were left as they were.` : '';
  return `Found ${who} across ${lines}.${rest}`;
}

/** A speaker key the core can split ("S3") */
export const numbered = (key: string) => /^S\d+$/.test(key);

'use client';

// "Detect speakers" on a meeting (plan AE6, work package 5): works out who spoke each line from
// the saved audio, on this computer. Asks how many people spoke (or estimates it), whether to
// remember the voices, downloads the speaker model the first time, shows progress with Stop, and
// says why when this meeting's audio cannot be used.

import { useEffect, useId, useRef, useState } from 'react';
import { problemText } from '@/lib/api';
import { size } from '@/lib/format';
import { useKeepFocus } from '@/lib/keepFocus';
import type { DownloadEvent } from '@/lib/types';
import {
  detectionView,
  detectSpeakers,
  downloadSpeakerModel,
  foundText,
  onDetectionProgress,
  onSpeakerModelDownload,
  stepShare,
  stepText,
  stopDetecting,
  VOICES,
  type DetectionProgress,
  type DetectionView,
} from '@/lib/whoSpoke';

const MOST = 8;

export function DetectSpeakers({ meetingId, onClose }: { meetingId: string; onClose: () => void }) {
  const [view, setView] = useState<DetectionView | null>(null);
  const [people, setPeople] = useState('');
  const [remember, setRemember] = useState(true);
  const [progress, setProgress] = useState<DetectionProgress | null>(null);
  const [running, setRunning] = useState(false);
  // Started from this dialog, which then hears how it ends; one that was already going does not say
  const [mine, setMine] = useState(false);
  const [download, setDownload] = useState<DownloadEvent | null>(null);
  const [found, setFound] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const title = useId();

  const read = () =>
    detectionView(meetingId).then(
      (v) => {
        setView(v);
        if (v.running?.meeting_id === meetingId) {
          setRunning(true);
          setProgress(v.running);
        }
      },
      (e) => setProblem(problemText(e)),
    );

  useEffect(() => {
    void read();
    const stops: (() => void)[] = [];
    let live = true;
    const keep = (p: Promise<() => void>) => p.then((stop) => (live ? stops.push(stop) : stop()));
    keep(
      onDetectionProgress((p) => {
        if (p.meeting_id === meetingId) setProgress(p);
      }),
    );
    keep(
      onSpeakerModelDownload((e) => {
        if (e.model !== VOICES) return;
        setDownload(e);
        if (e.state !== 'downloading') void read();
      }),
    );
    return () => {
      live = false;
      stops.forEach((stop) => stop());
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [meetingId]);

  // One already going when the dialog opened: looked at again until it is over
  useEffect(() => {
    if (!running || mine) return;
    const again = window.setInterval(() => {
      detectionView(meetingId).then(
        (v) => {
          if (v.running?.meeting_id === meetingId) return;
          setView(v);
          setRunning(false);
          setProgress(null);
        },
        () => {},
      );
    }, 1000);
    return () => window.clearInterval(again);
  }, [running, mine, meetingId]);
  const held = running && mine;

  const start = async () => {
    setMine(true);
    setProblem(null);
    setFound(null);
    setRunning(true);
    setProgress(null);
    try {
      const done = await detectSpeakers(meetingId, people ? Number(people) : null, remember);
      setFound(foundText(done));
      void read();
    } catch (e) {
      setProblem(problemText(e));
    } finally {
      setRunning(false);
      setMine(false);
      setProgress(null);
    }
  };

  const fetchModel = async () => {
    setProblem(null);
    try {
      await downloadSpeakerModel(VOICES);
    } catch (e) {
      setProblem(problemText(e));
    }
  };

  useKeepFocus(box);

  const model = view?.models.find((m) => m.id === VOICES);
  const downloading = Boolean(model?.downloading) || download?.state === 'downloading';
  const share = download?.state === 'downloading' && download.total ? download.done / download.total : 0;
  const ready = model?.state === 'installed';
  const bar = stepShare(progress);

  return (
    <div className="quit-backdrop" onMouseDown={(e) => e.target === e.currentTarget && !held && onClose()}>
      <div
        className="quit-question detect-speakers"
        role="dialog"
        aria-modal="true"
        aria-labelledby={title}
        tabIndex={-1}
        ref={box}
        onKeyDown={(e) => e.key === 'Escape' && !held && onClose()}
      >
        <h2 id={title}>Detect speakers</h2>
        <p>Works out who spoke each line by comparing the voices in the recording. It runs on this computer and nothing is uploaded.</p>

        {!view && !problem && <p className="detect-wait">Looking at the recording&hellip;</p>}

        {view?.reason && (
          <p className="detect-reason" role="status">
            {view.reason} Speakers are found from a meeting&rsquo;s saved audio, so they cannot be detected here.
          </p>
        )}

        {view && !view.reason && !ready && (
          <div className="detect-download">
            {downloading ? (
              <>
                <p role="status">Downloading the voice model, {Math.floor(share * 100)}%</p>
                <span className="progress" aria-hidden="true">
                  <span style={{ width: `${share * 100}%` }} />
                </span>
              </>
            ) : (
              <>
                <p>
                  First, a one-time download of the voice model ({size(model?.size ?? 0)}). After that, detection works offline.
                  {model?.state === 'set_aside' && ' The copy on this computer failed its check, so it is downloaded again.'}
                </p>
                <button type="button" className="settings-button" onClick={() => void fetchModel()}>
                  Download voice model
                </button>
              </>
            )}
          </div>
        )}

        {view && !view.reason && ready && !running && !found && (
          <div className="detect-choices">
            <label className="detect-people">
              How many people spoke?{' '}
              <select value={people} onChange={(e) => setPeople(e.target.value)}>
                <option value="">Not sure (estimate it)</option>
                {Array.from({ length: MOST }, (_, i) => i + 1).map((n) => (
                  <option key={n} value={n}>
                    {n} {n === 1 ? 'person' : 'people'}
                  </option>
                ))}
              </select>
            </label>
            <p className="rec-hint">If you know the number, choose it: that is more accurate than estimating. Similar voices can be mistaken for one person.</p>
            <label className="sys-choice">
              <input type="checkbox" checked={remember} onChange={(e) => setRemember(e.target.checked)} />
              Remember these voices to suggest names in future meetings
            </label>
            <p className="rec-hint">Kept only on this computer. You can erase anyone&rsquo;s voice from the People page.</p>
            {view.has_speakers && (
              <p className="rec-hint">
                This replaces the current speaker labels. Names you have already given stay with the voices that still match, and lines whose speaker you chose yourself
                stay as they are.
              </p>
            )}
          </div>
        )}

        {running && (
          <div className="detect-progress">
            <p role="status">{stepText(progress)}</p>
            <span className="progress" aria-hidden="true" data-unsure={bar == null}>
              <span style={{ width: `${(bar ?? 1) * 100}%` }} />
            </span>
          </div>
        )}

        {found && (
          <p className="detect-found" role="status">
            {found}
          </p>
        )}
        {problem && (
          <p className="summary-problem" role="alert">
            {problem}
          </p>
        )}

        <div className="quit-buttons">
          {running ? (
            <>
              {!mine && (
                <button type="button" className="quit-keep" onClick={onClose}>
                  Close
                </button>
              )}
              <button type="button" className="quit-keep" onClick={() => void stopDetecting()}>
                Stop
              </button>
            </>
          ) : (
            <>
              <button type="button" className="quit-keep" onClick={onClose}>
                {found ? 'Done' : 'Cancel'}
              </button>
              {view && !view.reason && ready && !found && (
                <button type="button" className="quit-stop" onClick={() => void start()}>
                  {problem ? 'Try again' : 'Detect speakers'}
                </button>
              )}
            </>
          )}
        </div>
      </div>
    </div>
  );
}

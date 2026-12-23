'use client';

// Listening to a meeting (a prototype): play its saved audio, from the start or from any line's
// time, with the line being said marked in the transcript. The short version plays only the
// moments the summary cites, one after the other, and shows what the summary says about each.

import { useCallback, useEffect, useImperativeHandle, useMemo, useRef, useState, type Ref } from 'react';
import { clock, length as spoken, lineAt } from '@/lib/format';
import { audioSrc, clipAt, clipsLength, isShort, keepSpeed, LEAD, listenProblem, readSpeed, shortVersion, SPEEDS } from '@/lib/listen';
import type { DecisionTime, Segment } from '@/lib/types';

export type ListenHandle = { playAt: (seconds: number) => void };

const STEP = 10;

export function Listen({ meetingId, segments, summary, decisions, length, handle }: { meetingId: string; segments: Segment[]; summary: string | null; decisions: DecisionTime[]; length: number | null; handle: Ref<ListenHandle> }) {
  const audio = useRef<HTMLAudioElement>(null);
  /** Where to begin once the audio is known (a place set before that can be lost) */
  const begin = useRef<number | null>(null);
  const [playing, setPlaying] = useState(false);
  const [now, setNow] = useState(0);
  const [found, setFound] = useState<number | null>(null);
  const [speed, setSpeed] = useState(1);
  const [short, setShort] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const total = found ?? length ?? 0;
  const clips = useMemo(() => shortVersion(segments, summary, decisions, length), [segments, summary, decisions, length]);
  const offered = isShort(clips, length);
  const clip = short ? clipAt(clips, now) : -1;

  useEffect(() => setSpeed(readSpeed()), []);
  // Taken off the page, an audio element would play on
  useEffect(() => {
    const el = audio.current;
    return () => el?.pause();
  }, []);

  const play = useCallback(
    async (from?: number) => {
      const el = audio.current;
      if (!el) return;
      setProblem(null);
      try {
        if (!el.getAttribute('src')) el.src = audioSrc(meetingId);
        if (from !== undefined) {
          begin.current = el.readyState === 0 ? from : null;
          el.currentTime = from;
          setNow(from);
        }
        await el.play();
      } catch (e) {
        // Paused again, or moved on, before it began
        if (e instanceof DOMException && e.name === 'AbortError') return;
        const why = await listenProblem(meetingId).catch(() => null);
        // Asked for afresh the next time
        el.removeAttribute('src');
        setPlaying(false);
        setProblem(why ?? 'This audio could not be played here. Open the recording folder to play it in another app.');
      }
    },
    [meetingId],
  );
  useEffect(() => {
    if (audio.current) audio.current.playbackRate = speed;
  }, [speed, playing]);

  // The line being said is marked straight on the page: a long transcript is not drawn again
  const marked = useRef<Element | null>(null);
  const mark = useCallback((el: Element | null) => {
    if (marked.current === el) return;
    marked.current?.removeAttribute('data-saying');
    el?.setAttribute('data-saying', 'true');
    marked.current = el;
  }, []);
  useEffect(() => () => mark(null), [mark]);

  const onTime = () => {
    const el = audio.current;
    if (!el) return;
    let t = el.currentTime;
    if (short) {
      const i = clipAt(clips, t);
      if (i < 0) {
        // The last moment is over: the next press begins again
        el.pause();
        t = clips[0].from;
        el.currentTime = t;
      } else if (t < clips[i].from - 0.5) {
        t = clips[i].from;
        el.currentTime = t;
      }
    }
    setNow(t);
    const line = el.paused ? null : lineAt(segments, 1, short ? t + LEAD : t);
    mark(line ? document.getElementById(`line-${line.id}`) : null);
  };

  const goTo = (seconds: number) => {
    const t = Math.min(Math.max(seconds, 0), total);
    setNow(t);
    const el = audio.current;
    if (el?.getAttribute('src')) el.currentTime = t;
    else if (el) void play(t);
  };
  /** Leaving the moments: the whole meeting plays on from there */
  const jump = (seconds: number) => {
    setShort(false);
    goTo(seconds);
  };
  useImperativeHandle(handle, () => ({
    playAt: (seconds) => {
      setShort(false);
      void play(seconds);
    },
  }), [play]);

  const toggle = () => {
    if (playing) audio.current?.pause();
    else void play(short && clip >= 0 && now < clips[clip].from ? clips[clip].from : audio.current?.getAttribute('src') ? undefined : now);
  };
  const toggleShort = () => {
    if (short) {
      setShort(false);
      return;
    }
    setShort(true);
    void play(clips[0].from);
  };

  return (
    <section className="listen" aria-label="Listen">
      <audio
        ref={audio}
        preload="none"
        onPlay={() => setPlaying(true)}
        onPause={() => {
          setPlaying(false);
          mark(null);
        }}
        onLoadedMetadata={(e) => {
          if (begin.current !== null) e.currentTarget.currentTime = begin.current;
          begin.current = null;
        }}
        onTimeUpdate={onTime}
        onDurationChange={(e) => setFound(Number.isFinite(e.currentTarget.duration) ? e.currentTarget.duration : null)}
      />
      <div className="listen-row">
        <button type="button" className="settings-button listen-play" onClick={toggle}>
          {playing ? 'Pause' : 'Play'}
        </button>
        <button type="button" className="quiet-button" aria-label={`Back ${STEP} seconds`} onClick={() => jump(now - STEP)}>
          &minus;{STEP}
        </button>
        <button type="button" className="quiet-button" aria-label={`Forward ${STEP} seconds`} onClick={() => jump(now + STEP)}>
          +{STEP}
        </button>
        <input type="range" min={0} max={Math.max(1, Math.floor(total))} step={1} value={Math.min(Math.floor(now), Math.floor(total))} aria-label="Place in the recording" aria-valuetext={`${clock(now)} of ${clock(total)}`} onChange={(e) => jump(Number(e.target.value))} />
        <span className="listen-time">
          {clock(now)} / {clock(total)}
        </span>
        <select
          aria-label="Speed"
          value={speed}
          onChange={(e) => {
            setSpeed(Number(e.target.value));
            keepSpeed(Number(e.target.value));
          }}
        >
          {SPEEDS.map((s) => (
            <option key={s} value={s}>
              {s}×
            </option>
          ))}
        </select>
        {offered && (
          <button type="button" className="settings-button" aria-pressed={short} title="Only the moments the summary points to" onClick={toggleShort}>
            Short version, {spoken(clipsLength(clips))}
          </button>
        )}
      </div>
      {short && clip >= 0 && (
        <div className="listen-moment">
          <p aria-live="polite">
            <span className="model-note">
              Moment {clip + 1} of {clips.length}
            </span>{' '}
            {clips[clip].says.join(' ')}
          </p>
          <button type="button" className="quiet-button" disabled={clip === 0} onClick={() => goTo(clips[clip - 1].from)}>
            Previous
          </button>
          <button type="button" className="quiet-button" disabled={clip === clips.length - 1} onClick={() => goTo(clips[clip + 1].from)}>
            Next
          </button>
        </div>
      )}
      {problem && (
        <p className="summary-problem" role="alert">
          {problem}
        </p>
      )}
    </section>
  );
}

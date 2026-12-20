'use client';

// Home: the title, today's date, the paper scene with the leaf as the record button, the
// microphone, and Ask across meetings. While a recording goes on, the leaf opens it.

import Link from 'next/link';
import { useRouter } from 'next/navigation';
import { useEffect, useState } from 'react';
import { useLibrary } from '@/components/Library';
import { PaperBand } from '@/components/Paper';
import { AskBox } from '@/components/AskBox';
import { useRecorder } from '@/components/Recorder';
import { MicrophoneChoice, RecordingNote, SystemAudioChoice } from '@/components/RecordingOptions';
import { clock } from '@/lib/recording';

export default function Home() {
  const { status, reload } = useLibrary();
  const r = useRecorder();
  const router = useRouter();
  const [band, setBand] = useState(320);
  const [today, setToday] = useState('');
  useEffect(() => {
    const fit = () => setBand(Math.round(Math.min(360, Math.max(240, window.innerHeight * 0.4))));
    fit();
    window.addEventListener('resize', fit);
    setToday(new Date().toLocaleDateString(undefined, { weekday: 'long', month: 'long', day: 'numeric' }));
    return () => window.removeEventListener('resize', fit);
  }, []);
  const recording = r.live && r.live.phase !== 'saved';
  const record = async () => {
    if (recording) {
      router.push('/record/');
      return;
    }
    if (await r.start()) {
      void reload();
      router.push('/record/');
    }
  };
  return (
    <div className="home" data-testid="home">
      <h1>Record &amp; Transcribe</h1>
      <p className="today">{today}</p>
      <div style={{ width: '100%', marginTop: 16 }}>
        <PaperBand height={band} onLeaf={status?.ready ? () => void record() : undefined} leafLabel={recording ? 'Open the recording' : 'Record'} busy={r.busy} />
      </div>
      {status?.ready && (
        <>
          {recording ? (
            <p className="home-hint">
              <Link href="/record/">Recording now, {clock(r.live?.seconds ?? 0)}. Open it</Link>
            </p>
          ) : (
            <p className="home-hint">{r.busy ? 'Starting\u2026' : 'Tap the leaf to record'}</p>
          )}
          {r.problem && <RecordingNote text={r.problem} />}
          {!recording && (
            <div className="home-options">
              <MicrophoneChoice />
              <SystemAudioChoice />
              {r.info?.model_problem && <p className="rec-hint">{r.info.model_problem}</p>}
            </div>
          )}
          {r.info && r.info.recovered.length > 0 && (
            <div className="recovered" role="status">
              {r.info.recovered.map((m) => (
                <p key={m.meeting_id}>
                  An unfinished recording was saved: <Link href={`/meeting/?id=${encodeURIComponent(m.meeting_id)}`}>{m.title}</Link>
                  {m.problem ? ` (${m.problem})` : ''}
                </p>
              ))}
            </div>
          )}
          <div className="home-ask">
            <AskBox meetingId={null} />
          </div>
        </>
      )}
      {status && !status.ready && <p className="problem" role="alert">{status.problem}</p>}
    </div>
  );
}

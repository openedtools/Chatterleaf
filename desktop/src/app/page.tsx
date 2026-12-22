'use client';

// Home: the title, today's date, the paper scene with the leaf as the record button, the
// microphone, and Ask across meetings. While a recording goes on, the leaf opens it. Opened from a
// folder's "+" (/?folder=<id>), the new meeting goes into that folder, shown above the leaf.

import Link from 'next/link';
import { usePathname, useRouter, useSearchParams } from 'next/navigation';
import { Suspense, useEffect, useState } from 'react';
import { leafColour, useLibrary } from '@/components/Library';
import { LeafMark, PaperBand } from '@/components/Paper';
import { AskBox } from '@/components/AskBox';
import { useRecorder } from '@/components/Recorder';
import { MicrophoneChoice, RecordingNote, SystemAudioChoice } from '@/components/RecordingOptions';
import { clock } from '@/lib/recording';
import { startImport, useImportRunning } from '@/components/ImportProgress';
import { cancelImport, pickAudioFile } from '@/lib/importing';
import { ContinueLatest, LibraryOffer } from '@/components/HomeMore';
import { useNewMeeting } from '@/components/MeetingActions';
import { LanguageChoice, PermissionWarning, RecordLinks, recordOptions, TranscriptOnlyChoice } from '@/components/RecordChoices';

export default function Home() {
  return (
    <Suspense fallback={null}>
      <HomePage />
    </Suspense>
  );
}

function HomePage() {
  const { status, reload, listing } = useLibrary();
  const r = useRecorder();
  const importRunning = useImportRunning();
  const router = useRouter();
  const path = usePathname();
  const asked = useSearchParams().get('folder');
  const into = listing?.folders.find((f) => f.id === asked) ?? null;
  const newMeeting = useNewMeeting();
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
  const record = async (kind: 'thoughts' | null = null) => {
    if (recording) {
      router.push('/record/');
      return;
    }
    // Thoughts go into their own folder (the core files them)
    const options = await recordOptions(r.info?.transcript_only ?? false, kind);
    if (await r.start(kind ? null : (into?.id ?? null), options)) {
      void reload();
      router.push('/record/');
    }
  };
  // Parity: another part of the latest recording, as "Record more" on its own page
  const more = async (id: string) => {
    const { language } = await recordOptions(r.info?.transcript_only ?? false);
    if (await r.start(null, { language, continues: id })) {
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
          {into && !recording && (
            <p className="home-folder" role="status">
              <LeafMark size={14} colour={leafColour(into.leaf)} vein={false} />
              New meeting in {into.name}
              <button type="button" className="quiet-button" aria-label={`Not in ${into.name}`} onClick={() => router.replace(path)}>
                Not in a folder
              </button>
            </p>
          )}
          {recording ? (
            <p className="home-hint">
              <Link href="/record/">
                {r.live?.phase === 'saving' ? 'Saving the recording' : `${r.live?.phase === 'paused' ? 'Paused' : 'Recording now'}, ${clock(r.live?.seconds ?? 0)}`}. Open it
              </Link>
            </p>
          ) : importRunning ? (
            <p className="home-hint" role="status">
              An import is running: stop it to record.{' '}
              <button type="button" className="quiet-button" onClick={() => void cancelImport()}>
                Stop import
              </button>
            </p>
          ) : (
            <p className="home-hint">{r.busy ? 'Starting\u2026' : 'Tap the leaf to record'}</p>
          )}
          {!recording && !importRunning && <ContinueLatest onContinue={(id) => void more(id)} busy={r.busy} />}
          {r.problem && <RecordingNote text={r.problem} />}
          {!recording && <LibraryOffer onJoined={() => void reload()} />}
          {!recording && (
            <div className="home-options">
              <RecordLinks
                onThoughts={() => void record('thoughts')}
                onNotes={() => void newMeeting.make(into?.id ?? null)}
                onImport={() => void pickAudioFile().then((path) => (path ? startImport(path, into?.id ?? null) : undefined))}
                busy={r.busy}
              />
              <PermissionWarning />
              <MicrophoneChoice />
              <SystemAudioChoice />
              <TranscriptOnlyChoice />
              <LanguageChoice />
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

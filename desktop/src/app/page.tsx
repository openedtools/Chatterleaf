'use client';

// Home: the title, today's date, the paper scene with the leaf, and Ask across meetings.
// Recording comes in a later phase.

import { useEffect, useState } from 'react';
import { useLibrary } from '@/components/Library';
import { PaperBand } from '@/components/Paper';
import { AskBox } from '@/components/AskBox';

export default function Home() {
  const { status } = useLibrary();
  const [band, setBand] = useState(320);
  const [today, setToday] = useState('');
  useEffect(() => {
    const fit = () => setBand(Math.round(Math.min(360, Math.max(240, window.innerHeight * 0.4))));
    fit();
    window.addEventListener('resize', fit);
    setToday(new Date().toLocaleDateString(undefined, { weekday: 'long', month: 'long', day: 'numeric' }));
    return () => window.removeEventListener('resize', fit);
  }, []);
  return (
    <div className="home" data-testid="home">
      <h1>Record &amp; Transcribe</h1>
      <p className="today">{today}</p>
      <div style={{ width: '100%', marginTop: 16 }}>
        <PaperBand height={band} />
      </div>
      <p className="later">Recording arrives in a later build of this app.</p>
      {status?.ready && (
        <div className="home-ask">
          <AskBox meetingId={null} />
        </div>
      )}
      {status && !status.ready && <p className="problem" role="alert">{status.problem}</p>}
    </div>
  );
}

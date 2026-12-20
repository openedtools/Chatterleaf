'use client';

// One saved meeting, by ?id= (the app is a static export: no server routes).

import { Suspense, useEffect, useState } from 'react';
import { useSearchParams } from 'next/navigation';
import { useLibrary } from '@/components/Library';
import { MeetingView } from '@/components/MeetingView';
import { getMeeting } from '@/lib/api';
import type { Meeting } from '@/lib/types';

type Loaded = { id: string; meeting: Meeting | null; problem?: string };

function MeetingPage() {
  const params = useSearchParams();
  const id = params.get('id');
  const t = params.get('t');
  const at = t != null && /^\d+$/.test(t) ? Number(t) : null;
  const { status } = useLibrary();
  const [loaded, setLoaded] = useState<Loaded | null>(null);
  useEffect(() => {
    if (!id || !status?.ready) return;
    let live = true;
    getMeeting(id)
      .then((meeting) => live && setLoaded({ id, meeting }))
      .catch((e) => live && setLoaded({ id, meeting: null, problem: String(e) }));
    return () => {
      live = false;
    };
  }, [id, status?.ready]);

  if (status && !status.ready) return <p className="problem" role="alert">{status.problem}</p>;
  if (!id) return <p className="problem">No meeting was chosen.</p>;
  if (!loaded || loaded.id !== id) return null;
  if (loaded.problem) return <p className="problem" role="alert">{loaded.problem}</p>;
  if (!loaded.meeting) return <p className="problem">This meeting is no longer in the library.</p>;
  return <MeetingView key={id} meeting={loaded.meeting} at={at} />;
}

export default function Page() {
  return (
    <Suspense fallback={null}>
      <MeetingPage />
    </Suspense>
  );
}

'use client';

// One saved meeting, by ?id= (the app is a static export: no server routes). AE6: opened with
// its first lines, parts and audio (the rest of a long transcript comes in pages); a meeting New
// meeting just made opens with My notes ready, and goes away again if it is left empty.

import { Suspense, useEffect, useState } from 'react';
import { useSearchParams } from 'next/navigation';
import { useLibrary } from '@/components/Library';
import { MeetingView } from '@/components/MeetingView';
import { discardEmptyMeeting, getMeeting, openMeeting } from '@/lib/api';
import { DISCARD_AFTER_MS, forgetFresh, freshTitle, meetingInUse } from '@/lib/meetings';
import type { Meeting, Opened } from '@/lib/types';

type Loaded = { id: string; meeting: Meeting | null; opened?: Omit<Opened, 'meeting'>; problem?: string };

/** The first look; a core without meeting_open (the browser tests' plain stand-in) gives the whole meeting */
async function firstLook(id: string): Promise<Loaded> {
  try {
    const o = await openMeeting(id);
    if (!o) return { id, meeting: null };
    const { meeting, ...opened } = o;
    return { id, meeting, opened };
  } catch (e) {
    if (!String(e).includes('no such command')) throw e;
    return { id, meeting: await getMeeting(id) };
  }
}

function MeetingPage() {
  const params = useSearchParams();
  const id = params.get('id');
  const t = params.get('t');
  const at = t != null && /^\d+$/.test(t) ? Number(t) : null;
  const { status, dropMeeting } = useLibrary();
  const fresh = params.get('new') === '1';
  const [loaded, setLoaded] = useState<Loaded | null>(null);
  useEffect(() => {
    if (!id || !status?.ready) return;
    let live = true;
    firstLook(id)
      .then((l) => live && setLoaded(l))
      .catch((e) => live && setLoaded({ id, meeting: null, problem: String(e) }));
    return () => {
      live = false;
    };
  }, [id, status?.ready]);

  // An empty new meeting is tidied away a moment after leaving it (coming back keeps it)
  useEffect(() => {
    if (!id) return;
    return () => {
      const title = freshTitle(id);
      if (!title) return;
      window.setTimeout(() => {
        if (new URLSearchParams(window.location.search).get('id') === id) return;
        // Notes not saved yet (or a save that failed), or Record starting on it: kept, and the
        // core checks again that nothing at all is in it
        if (meetingInUse(id)) return;
        discardEmptyMeeting(id, title)
          .then((gone) => {
            forgetFresh(id);
            if (gone) dropMeeting(id);
          })
          .catch(() => {});
      }, DISCARD_AFTER_MS);
    };
  }, [id, dropMeeting]);

  if (status && !status.ready) return <p className="problem" role="alert">{status.problem}</p>;
  if (!id) return <p className="problem">No meeting was chosen.</p>;
  if (!loaded || loaded.id !== id) return null;
  if (loaded.problem) return <p className="problem" role="alert">{loaded.problem}</p>;
  if (!loaded.meeting) return <p className="problem">This meeting is no longer in the library.</p>;
  return <MeetingView key={id} meeting={loaded.meeting} at={at} totalLines={loaded.opened?.total_lines} parts={loaded.opened?.parts} audio={loaded.opened?.audio ?? null} next={loaded.opened?.next ?? null} fresh={fresh} />;
}

export default function Page() {
  return (
    <Suspense fallback={null}>
      <MeetingPage />
    </Suspense>
  );
}

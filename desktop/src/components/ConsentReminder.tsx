'use client';

// The recording reminder (plan AE5b, F-CON-1 to 3): a small card after Record that never blocks
// the recording. "Got it" closes it; "Never show this again" turns the reminder off (it can be
// turned back on in Settings, Privacy); "Read more" opens the guidance. Not shown for thoughts.

import Link from 'next/link';
import { useEffect, useState } from 'react';
import { inApp, preferences, setReminder } from '@/lib/api';
import { useRecorder } from './Recorder';

const SEEN = 'chatterleaf:reminder-seen';

export function ConsentReminder() {
  const { live, started } = useRecorder();
  const [on, setOn] = useState(false);
  const [never, setNever] = useState(false);
  const meeting = live?.meeting_id ?? null;
  const thoughts = started?.kind === 'thoughts' || live?.title.startsWith('Thoughts, ');
  useEffect(() => {
    if (!inApp() || !meeting || thoughts) return;
    if (window.sessionStorage.getItem(SEEN) === meeting) return;
    let gone = false;
    preferences()
      .then((p) => !gone && setOn(p.reminder))
      .catch(() => {});
    return () => {
      gone = true;
    };
  }, [meeting, thoughts]);
  if (!on || !meeting || thoughts) return null;
  const close = () => {
    window.sessionStorage.setItem(SEEN, meeting);
    setOn(false);
    if (never) void setReminder(false).catch(() => {});
  };
  return (
    <aside className="consent-card" aria-labelledby="consent-title">
      <h2 id="consent-title">Tell people you are recording</h2>
      <p>
        The rules for recording and transcribing a conversation differ from place to place, and some apply even when no audio is kept. A good habit: tell everyone, wait for
        a clear yes, and follow your organization&apos;s policy. This is general guidance, not legal advice.
      </p>
      <div className="consent-actions">
        <label className="sys-choice">
          <input type="checkbox" checked={never} onChange={(e) => setNever(e.target.checked)} />
          Never show this again
        </label>
        <Link className="text-link" href="/consent/" onClick={close}>
          Read more
        </Link>
        <button type="button" className="consent-got" onClick={close} autoFocus>
          Got it
        </button>
      </div>
    </aside>
  );
}

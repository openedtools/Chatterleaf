'use client';

// "More" on a meeting page (plan AE5b): what is done to the meeting as a whole, kept in one menu
// so the page stays calm: recording more into it, transcribing its audio again into a new
// meeting, copies and exports. AE6 package 5 adds Detect speakers (DetectSpeakers.tsx).

import { useEffect, useState } from 'react';
import { useRouter } from 'next/navigation';
import type { Meeting } from '@/lib/types';
import { problemText } from '@/lib/api';
import { transcribeAgain } from '@/lib/importing';
import { IMPORT_PROBLEM } from './ImportProgress';
import { Menu, type MenuItem } from './Menu';
import { recordOptions } from './RecordChoices';
import { useRecorder } from './Recorder';
import { say } from './Handoff';
import { DetectSpeakers } from './DetectSpeakers';

export function MeetingMore({ meeting, extra = [] }: { meeting: Meeting; extra?: MenuItem[] }) {
  const r = useRecorder();
  const router = useRouter();
  const [asked, setAsked] = useState(false);
  const [detecting, setDetecting] = useState(false);
  // A refusal (the folder is not there, an import is running) is said where the person is
  useEffect(() => {
    if (asked && r.problem) {
      say(r.problem);
      setAsked(false);
    }
  }, [asked, r.problem]);
  const items: MenuItem[] = [...extra];
  const recording = r.live && r.live.phase !== 'saved';
  if (!meeting.elsewhere && !recording) {
    items.unshift({
      key: 'more',
      label: 'Record more',
      onChoose: () => {
        setAsked(true);
        void recordOptions(r.info?.transcript_only ?? false)
          // The part follows the meeting (audio or transcript only), not the switch on Home
          .then(({ language }) => r.start(null, { language, continues: meeting.id }))
          .then((started) => {
            if (started) {
              setAsked(false);
              router.push('/record/');
            }
          });
      },
    });
  }
  if (!meeting.elsewhere) {
    items.push({
      key: 'again',
      label: 'Transcribe again',
      onChoose: () => {
        void recordOptions(false)
          .then((options) => transcribeAgain(meeting.id, options))
          .catch((e) => window.dispatchEvent(new CustomEvent(IMPORT_PROBLEM, { detail: problemText(e) })));
      },
    });
  }
  // ===== AE6 package 5: speakers from the saved audio =====
  if (!meeting.elsewhere && meeting.kind !== 'thoughts') {
    items.push({ key: 'speakers', label: 'Detect speakers', onChoose: () => setDetecting(true) });
  }
  if (items.length === 0) return null;
  return (
    <>
      <Menu label="More for this meeting" button={<span>More</span>} items={items} align="right" />
      {detecting && <DetectSpeakers meetingId={meeting.id} onClose={() => setDetecting(false)} />}
    </>
  );
}

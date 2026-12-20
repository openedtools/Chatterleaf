'use client';

// "More" on a meeting page (plan AE5b): what is done to the meeting as a whole, kept in one menu
// so the page stays calm: transcribing its audio again into a new meeting, and (later steps)
// copies and exports.

import type { Meeting } from '@/lib/types';
import { problemText } from '@/lib/api';
import { transcribeAgain } from '@/lib/importing';
import { IMPORT_PROBLEM } from './ImportProgress';
import { Menu, type MenuItem } from './Menu';
import { recordOptions } from './RecordChoices';

export function MeetingMore({ meeting, extra = [] }: { meeting: Meeting; extra?: MenuItem[] }) {
  const items: MenuItem[] = [...extra];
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
  if (items.length === 0) return null;
  return <Menu label="More for this meeting" button={<span>More</span>} items={items} align="right" />;
}

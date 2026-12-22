'use client';

// Parity: under "Keep recordings" in Settings, Privacy: what deleting cannot do, the daily check
// on Windows, and what is on the disk that the setting does not delete, or has not deleted yet.

import Link from 'next/link';
import { useEffect, useState } from 'react';
import { inApp, problemText } from '@/lib/api';
import { size } from '@/lib/format';
import { dailyCheck, storageLists, type DailyCheck, type Kept, type StorageLists } from '@/lib/parity-recording';
import { speakerSettings } from '@/lib/whoSpoke';
import type { RetentionView } from '@/lib/types';
import { Problem, Setting, Switch } from './parts';

/** F-TO-5: the two ways to end up without audio, in one sentence */
export const OFF_OR_TRANSCRIPT_ONLY =
  '"Only until the transcript is saved" writes an audio file and deletes it afterwards; "Transcript only", under Recording, never writes one.';

/** F-RET-10: what deletion cannot do */
export function DeletingWords({ setting }: { setting: string }) {
  const [detects, setDetects] = useState<boolean | null>(null);
  useEffect(() => {
    if (inApp()) speakerSettings().then((s) => setDetects(s.detect_on_save), () => setDetects(null));
  }, []);
  return (
    <div className="deleting-words">
      <p>{OFF_OR_TRANSCRIPT_ONLY}</p>
      {setting === 'off' && detects === false && <p>With no audio kept, speakers cannot be detected afterwards.</p>}
      <p>
        Deleting takes the audio off this computer. It cannot reach copies elsewhere: a backup, a synced folder&apos;s own history (iCloud Drive keeps deleted files for 30
        days), or what a recovery tool can still read from the disk. Audio is deleted while Chatterleaf is open, so a recording can stay a little past its time.
      </p>
    </div>
  );
}

function Meetings({ title, kept }: { title: string; kept: Kept[] }) {
  if (!kept.length) return null;
  return (
    <div className="storage-list">
      <h3>{title}</h3>
      <ul>
        {kept.map((k) => (
          <li key={k.id}>
            <Link href={`/meeting/?id=${encodeURIComponent(k.id)}`}>{k.title}</Link> <span>{k.why}</span>
          </li>
        ))}
      </ul>
    </div>
  );
}

export function StorageSettings({ retention }: { retention: RetentionView | null }) {
  const [check, setCheck] = useState<DailyCheck | null>(null);
  const [lists, setLists] = useState<StorageLists | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  // Read again whenever the setting or the recordings changed
  useEffect(() => {
    if (!inApp() || !retention) return;
    let gone = false;
    dailyCheck().then((c) => !gone && setCheck(c), () => {});
    storageLists().then((l) => !gone && setLists(l), (e) => !gone && setProblem(problemText(e)));
    return () => {
      gone = true;
    };
  }, [retention]);
  const nothing = lists && !lists.unmanaged.length && !lists.kept_by_rules.length && !lists.past_but_kept.length && !lists.pending.length;
  return (
    <>
      {check?.available && retention?.setting !== 'keep' && (
        <Setting id="daily-audio-check" label="Check once a day when closed" hint="Windows starts Chatterleaf for a moment each day to delete audio past its time, with no window.">
          <Switch
            on={check.on}
            labelledBy="daily-audio-check-label"
            onChange={(on) => {
              setProblem(null);
              dailyCheck(on).then(setCheck, (e) => setProblem(problemText(e)));
            }}
          />
        </Setting>
      )}
      <Setting id="storage-lists" label="Audio still here, and why" wide hint="Only a list. Audio waiting to be deleted is tried again within the hour; the rest stays until you delete it.">
        {nothing && <span className="value">None. Every recording folder belongs to a meeting.</span>}
        {lists && (
          <>
            <Meetings title="Deletion pending" kept={lists.pending} />
            <Meetings title="Kept by the safety rules" kept={lists.kept_by_rules} />
            <Meetings title="Past their time, but kept" kept={lists.past_but_kept} />
            {lists.unmanaged.length > 0 && (
              <div className="storage-list">
                <h3>Recording folders without a meeting</h3>
                <ul>
                  {lists.unmanaged.map((u) => (
                    <li key={u.name}>
                      {u.name} <span>{size(u.bytes)}</span>
                    </li>
                  ))}
                </ul>
              </div>
            )}
          </>
        )}
      </Setting>
      <Problem text={problem} />
    </>
  );
}

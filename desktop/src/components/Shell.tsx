'use client';

// The window: the sidebar beside the page, and the torn paper corner at the top right. The welcome
// has the whole window to itself; when it ends, the sidebar slides in beside Home.

import { Suspense, useCallback, useEffect, useLayoutEffect, useState, type ReactNode } from 'react';
import { usePathname } from 'next/navigation';
import { LibraryProvider, useLibrary } from './Library';
import { QuitQuestion, RecorderProvider } from './Recorder';
import { Said } from './Handoff';
import { AfterRecording } from './AfterRecording';
import { FirstRun } from './FirstRun';
import { ImportProgress } from './ImportProgress';
import { SavingNote } from './SavingNote';
import { Corner } from './Paper';
import { Sidebar } from './Sidebar';
import { CornerNotices } from './CornerNotices';
import { keepFlag, readFlag, SIDEBAR_FOLDED_KEY } from '@/lib/meetings';

const useBeforePaint = typeof window === 'undefined' ? useEffect : useLayoutEffect;

function Frame({ children }: { children: ReactNode }) {
  const { reading } = useLibrary();
  // Settings stays plain: no art in the corner
  const path = usePathname();
  const plain = path.startsWith('/settings');
  const welcome = path.startsWith('/welcome');
  // Set in the same render that leaves the welcome, and kept, so nothing cuts the slide short
  const [was, setWas] = useState(welcome);
  const [arriving, setArriving] = useState(false);
  if (was !== welcome) {
    setWas(welcome);
    setArriving(was);
  }
  // The sidebar folded to its icons, as it was left (parity, Navigation)
  const [folded, setFolded] = useState(false);
  useBeforePaint(() => setFolded(readFlag(SIDEBAR_FOLDED_KEY)), []);
  const fold = useCallback((on: boolean) => {
    setFolded(on);
    keepFlag(SIDEBAR_FOLDED_KEY, on);
    // Only the welcome's end slides it in
    setArriving(false);
  }, []);
  return (
    <div className="shell" data-folded={folded || undefined} data-reading={reading} data-welcome={welcome || undefined} data-arriving={arriving || undefined}>
      {!welcome && (
        <Suspense fallback={<nav className="sidebar" />}>
          <Sidebar folded={folded} onFold={fold} />
        </Suspense>
      )}
      <main className="page">
        <div className="grain" aria-hidden="true" style={{ position: 'fixed' }} />
        {!plain && !welcome && <Corner />}
        {children}
        {!welcome && <ImportProgress />}
        {!welcome && <SavingNote />}
        <Said />
        <FirstRun />
        {!welcome && (
          <Suspense fallback={null}>
            <CornerNotices />
          </Suspense>
        )}
      </main>
    </div>
  );
}

export function Shell({ children }: { children: ReactNode }) {
  // The floating recorder is a small window of its own, with no sidebar or library
  const path = usePathname();
  if (path.startsWith('/float')) return <RecorderProvider>{children}</RecorderProvider>;
  return (
    <LibraryProvider>
      <RecorderProvider>
        <Frame>{children}</Frame>
        <QuitQuestion />
        <AfterRecording />
      </RecorderProvider>
    </LibraryProvider>
  );
}

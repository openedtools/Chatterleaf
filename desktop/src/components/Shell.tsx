'use client';

// The window: the sidebar beside the page, and the torn paper corner at the top right.

import { Suspense, type ReactNode } from 'react';
import { usePathname } from 'next/navigation';
import { LibraryProvider, useLibrary } from './Library';
import { QuitQuestion, RecorderProvider } from './Recorder';
import { Said } from './Handoff';
import { FirstRun } from './FirstRun';
import { ImportProgress } from './ImportProgress';
import { Corner } from './Paper';
import { Sidebar } from './Sidebar';
import { UpdateNotice } from './UpdateNotice';

function Frame({ children }: { children: ReactNode }) {
  const { reading } = useLibrary();
  // Settings stays plain: no art in the corner
  const plain = usePathname().startsWith('/settings');
  return (
    <div className="shell" data-reading={reading}>
      <Suspense fallback={<nav className="sidebar" />}>
        <Sidebar />
      </Suspense>
      <main className="page">
        <div className="grain" aria-hidden="true" style={{ position: 'fixed' }} />
        {!plain && <Corner />}
        {children}
        <ImportProgress />
        <Said />
        <FirstRun />
        <UpdateNotice />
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
      </RecorderProvider>
    </LibraryProvider>
  );
}

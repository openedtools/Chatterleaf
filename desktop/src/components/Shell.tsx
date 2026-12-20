'use client';

// The window: the sidebar beside the page, and the torn paper corner at the top right.

import { Suspense, type ReactNode } from 'react';
import { LibraryProvider, useLibrary } from './Library';
import { Corner } from './Paper';
import { Sidebar } from './Sidebar';

function Frame({ children }: { children: ReactNode }) {
  const { reading } = useLibrary();
  return (
    <div className="shell" data-reading={reading}>
      <Suspense fallback={<nav className="sidebar" />}>
        <Sidebar />
      </Suspense>
      <main className="page">
        <div className="grain" aria-hidden="true" style={{ position: 'fixed' }} />
        <Corner />
        {children}
      </main>
    </div>
  );
}

export function Shell({ children }: { children: ReactNode }) {
  return (
    <LibraryProvider>
      <Frame>{children}</Frame>
    </LibraryProvider>
  );
}

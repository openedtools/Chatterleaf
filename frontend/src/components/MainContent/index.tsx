'use client';

import React from 'react';
import { GRAIN } from '@/components/HomePaper';

interface MainContentProps {
  children: React.ReactNode;
}

const MainContent: React.FC<MainContentProps> = ({ children }) => {
  // Follows the sidebar's width through one variable (plan PS2)
  return (
    <main
      className="relative flex-1 min-w-0 overflow-hidden bg-paper"
      style={{ marginLeft: 'var(--sidebar-width, 4rem)' }}
    >
      {/* The page's paper grain, under every page, so the margin beside the sidebar matches (PAD7) */}
      <div aria-hidden="true" className="pointer-events-none absolute inset-0" style={{ ...GRAIN, opacity: 0.45 }} />
      <div className="relative pl-8 min-w-0 w-full max-w-full overflow-hidden">
        {children}
      </div>
    </main>
  );
};

export default MainContent;

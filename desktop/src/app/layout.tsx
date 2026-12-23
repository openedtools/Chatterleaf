import type { Metadata } from 'next';
import type { ReactNode } from 'react';
import '@fontsource-variable/source-sans-3';
import '@fontsource-variable/source-serif-4';
import './globals.css';
import { Shell } from '@/components/Shell';
import { AppEvents } from '@/components/AppEvents';
import { BOOT } from '@/lib/look';

export const metadata: Metadata = { title: 'Chatterleaf' };

export default function RootLayout({ children }: { children: ReactNode }) {
  return (
    <html lang="en" suppressHydrationWarning>
      <head>
        {/* The look chosen in Settings, before the first paint */}
        <script dangerouslySetInnerHTML={{ __html: BOOT }} />
      </head>
      <body>
        <Shell>{children}</Shell>
        <AppEvents />
      </body>
    </html>
  );
}

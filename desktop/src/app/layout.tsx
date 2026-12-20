import type { Metadata } from 'next';
import type { ReactNode } from 'react';
import '@fontsource-variable/source-sans-3';
import '@fontsource-variable/source-serif-4';
import './globals.css';
import { Shell } from '@/components/Shell';

export const metadata: Metadata = { title: 'Chatterleaf' };

export default function RootLayout({ children }: { children: ReactNode }) {
  return (
    <html lang="en">
      <body>
        <Shell>{children}</Shell>
      </body>
    </html>
  );
}

'use client';

// What the tray asks of the window: open Settings, or say why a recording could not start or
// stop. Also keeps the look in step when the system's light or dark changes.

import { useEffect, useState } from 'react';
import { useRouter } from 'next/navigation';
import { listen } from '@tauri-apps/api/event';
import { inApp } from '@/lib/api';

export function AppEvents() {
  const router = useRouter();
  const [notice, setNotice] = useState<string | null>(null);
  useEffect(() => {
    if (!inApp()) return;
    const offs = [
      listen('open-settings', () => router.push('/settings/')),
      listen<string>('tray-problem', (e) => setNotice(String(e.payload))),
      // AE6 package 5: why detection on save kept a recording's audio
      listen<string>('speaker-detection-note', (e) => setNotice(String(e.payload))),
    ];
    return () => offs.forEach((off) => void off.then((f) => f()));
  }, [router]);
  useEffect(() => {
    if (!notice) return;
    const t = window.setTimeout(() => setNotice(null), 8000);
    return () => window.clearTimeout(t);
  }, [notice]);
  if (!notice) return null;
  return (
    <div className="app-notice" role="alert">
      {notice}
    </div>
  );
}

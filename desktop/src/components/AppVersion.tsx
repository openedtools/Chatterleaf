'use client';

// The app's real version, as the sidebar's foot shows it (AE6), read from the app itself

import { useEffect, useState } from 'react';
import { getVersion } from '@tauri-apps/api/app';

export function AppVersion() {
  const [version, setVersion] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    getVersion()
      .then((v) => live && setVersion(v))
      .catch(() => {
        // Not known: the name alone
      });
    return () => {
      live = false;
    };
  }, []);
  return <span data-testid="app-version">{version ? `Chatterleaf ${version}` : 'Chatterleaf'}</span>;
}

'use client';

// The library as the whole window sees it: whether it opened, the meeting list, the folder chosen
// in the sidebar, and whether the reading view is on.

import { createContext, useContext, useEffect, useState, type ReactNode } from 'react';
import { libraryStatus, listMeetings } from '@/lib/api';
import type { LibraryStatus, Listing } from '@/lib/types';

type Library = {
  status: LibraryStatus | null;
  listing: Listing | null;
  /** The folder chosen in the sidebar; null for all meetings */
  folder: string | null;
  setFolder: (id: string | null) => void;
  reading: boolean;
  setReading: (on: boolean) => void;
};

const Context = createContext<Library | null>(null);

export function LibraryProvider({ children }: { children: ReactNode }) {
  const [status, setStatus] = useState<LibraryStatus | null>(null);
  const [listing, setListing] = useState<Listing | null>(null);
  const [folder, setFolder] = useState<string | null>(null);
  const [reading, setReading] = useState(false);
  useEffect(() => {
    let live = true;
    (async () => {
      try {
        const s = await libraryStatus();
        if (!live) return;
        setStatus(s);
        if (s.ready) {
          const l = await listMeetings();
          if (live) setListing(l);
        }
      } catch (e) {
        if (live) setStatus({ ready: false, problem: String(e) });
      }
    })();
    return () => {
      live = false;
    };
  }, []);
  return <Context.Provider value={{ status, listing, folder, setFolder, reading, setReading }}>{children}</Context.Provider>;
}

export function useLibrary(): Library {
  const library = useContext(Context);
  if (!library) throw new Error('useLibrary outside LibraryProvider');
  return library;
}

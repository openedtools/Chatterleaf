'use client';

// The library as the whole window sees it: whether it opened, the meeting list, the folder chosen
// in the sidebar, and whether the reading view is on.

import { createContext, useCallback, useContext, useEffect, useState, type ReactNode } from 'react';
import { listen } from '@tauri-apps/api/event';
import { inApp, libraryStatus, listMeetings, moveMeeting, onSummary } from '@/lib/api';
import { dropDraftsExcept } from '@/lib/summaryDrafts';
import type { LibraryStatus, Listing, MeetingRow } from '@/lib/types';

type Library = {
  status: LibraryStatus | null;
  listing: Listing | null;
  /** The folder chosen in the sidebar; null for all meetings */
  folder: string | null;
  setFolder: (id: string | null) => void;
  reading: boolean;
  setReading: (on: boolean) => void;
  /** Shows a meeting's new name in the list (after an automatic name) */
  renameMeeting: (id: string, title: string) => void;
  /** Shows how a meeting's notes now begin, while it has no name */
  openMeeting: (id: string, opening: string | null) => void;
  /** Reads the meeting list again (after a recording starts or is saved) */
  reload: () => Promise<void>;
  /** Files a meeting in a folder (null: in no folder); the list follows at once. Throws why not. */
  fileMeeting: (meetingId: string, folderId: string | null) => Promise<void>;
  /** AE6: a meeting just made, shown at once */
  addMeeting: (row: MeetingRow) => void;
  /** AE6: a meeting deleted or tidied away, gone from the list at once */
  dropMeeting: (id: string) => void;
};

/** Folder leaf colours, taking turns by the order folders were made in; no folder is the app's own */
const LEAF_TOKENS = ['--speaker-3', '--speaker-2', '--speaker-4', '--speaker-8'];
export function leafColour(leaf: number | null | undefined): string {
  return leaf == null ? 'rgb(var(--accent))' : `rgb(var(${LEAF_TOKENS[leaf % LEAF_TOKENS.length]}))`;
}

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
  const reload = useCallback(async () => {
    try {
      setListing(await listMeetings());
    } catch {
      // The list stays as it was; the next reload tries again
    }
  }, []);
  // A summary being changed by hand goes with its meeting
  useEffect(() => {
    if (listing) dropDraftsExcept(listing.meetings.map((m) => m.id));
  }, [listing]);
  // AE6: what sync brought in (a rename on another device, a new or deleted meeting) shows at once
  useEffect(() => {
    if (!inApp()) return;
    let gone = false;
    let stop: (() => void) | null = null;
    listen('vault-synced', () => void reload()).then((un) => {
      if (gone) un();
      else stop = un;
    });
    return () => {
      gone = true;
      stop?.();
    };
  }, [reload]);
  const addMeeting = useCallback((row: MeetingRow) => {
    setListing((l) => (l ? { ...l, meetings: [row, ...l.meetings.filter((m) => m.id !== row.id)] } : l));
  }, []);
  const dropMeeting = useCallback((id: string) => {
    setListing((l) => (l ? { ...l, meetings: l.meetings.filter((m) => m.id !== id) } : l));
  }, []);
  const renameMeeting = useCallback((id: string, title: string) => {
    setListing((l) => (l ? { ...l, meetings: l.meetings.map((m) => (m.id === id ? { ...m, title } : m)) } : l));
  }, []);
  const openMeeting = useCallback((id: string, opening: string | null) => {
    setListing((l) => (l && l.meetings.some((m) => m.id === id && (m.opening ?? null) !== opening) ? { ...l, meetings: l.meetings.map((m) => (m.id === id ? { ...m, opening } : m)) } : l));
  }, []);
  // Parity: a recording named by itself, whichever page is open
  useEffect(() => {
    if (!inApp()) return;
    const stop = onSummary((e) => {
      if (e.state === 'renamed' && e.title) renameMeeting(e.meeting_id, e.title);
    });
    return () => void stop.then((un) => un()).catch(() => {});
  }, [renameMeeting]);
  const fileMeeting = useCallback(async (meetingId: string, folderId: string | null) => {
    await moveMeeting(meetingId, folderId);
    setListing((l) => (l ? { ...l, meetings: l.meetings.map((m) => (m.id === meetingId ? { ...m, folder_id: folderId } : m)) } : l));
  }, []);
  return (
    <Context.Provider value={{ status, listing, folder, setFolder, reading, setReading, renameMeeting, openMeeting, reload, fileMeeting, addMeeting, dropMeeting }}>{children}</Context.Provider>
  );
}

export function useLibrary(): Library {
  const library = useContext(Context);
  if (!library) throw new Error('useLibrary outside LibraryProvider');
  return library;
}

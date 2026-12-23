'use client';

// The sidebar's search: titles, transcripts and typed notes. While words are
// typed the meeting list gives way to what was found, newest first, each with the line where the
// words are; choosing one opens the meeting at that line. Escape clears it. Command and F (Control
// and F off the Mac) comes here from anywhere but Settings, which has its own search. A search
// starts at two characters (one in Chinese, Japanese or Korean), and an answer to older words
// than the field now holds is dropped.

import Link from 'next/link';
import { usePathname } from 'next/navigation';
import { useEffect, useRef, useState } from 'react';
import { problemText, searchMeetings } from '@/lib/api';
import { isFindKey, longEnough } from '@/lib/keys';
import { listRow } from '@/lib/listRow';
import type { Found, Listing } from '@/lib/types';
import { leafColour } from './Library';
import { LeafMark } from './Paper';
import { SearchIcon } from './Icons';

/** How long typing rests before the search runs */
const SETTLE_MS = 180;

export function useSidebarSearch() {
  const [query, setQuery] = useState('');
  const [found, setFound] = useState<Found[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    const words = query.trim();
    setFound(null);
    setProblem(null);
    if (!longEnough(words)) return;
    // Cleared when the words change, so a slower answer to older words never shows
    let live = true;
    const t = window.setTimeout(() => {
      searchMeetings(words)
        .then((f) => {
          if (!live) return;
          setFound(f);
          setProblem(null);
        })
        .catch((e) => live && setProblem(problemText(e)));
    }, SETTLE_MS);
    return () => {
      live = false;
      window.clearTimeout(t);
    };
  }, [query]);
  return { query, setQuery, found, problem, searching: query.trim().length > 0 };
}

export function SearchField({ query, setQuery, focusNow = false }: { query: string; setQuery: (q: string) => void; focusNow?: boolean }) {
  const field = useRef<HTMLInputElement>(null);
  const path = usePathname();
  // The find keys unfolded the sidebar: on to the words
  useEffect(() => {
    if (focusNow) field.current?.focus();
  }, [focusNow]);
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (isFindKey(e) && !path.startsWith('/settings')) {
        e.preventDefault();
        field.current?.focus();
        field.current?.select();
      }
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [path]);
  return (
    <div className="side-search">
      <SearchIcon />
      <input
        ref={field}
        type="search"
        placeholder="Search meetings"
        aria-label="Search meetings"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === 'Escape') {
            e.preventDefault();
            setQuery('');
          }
        }}
      />
    </div>
  );
}

/** Where the words first appear in the text, in characters, case ignored as the core ignores it */
export function findFolded(text: string, words: string): number {
  const fold = (c: string) => Array.from(c.toLowerCase())[0] ?? c;
  const hay = Array.from(text).map(fold);
  const needle = Array.from(words).map(fold);
  if (!needle.length) return -1;
  for (let i = 0; i + needle.length <= hay.length; i++) if (needle.every((c, j) => hay[i + j] === c)) return i;
  return -1;
}

/** The words in a line, with the match marked (none when `at` is below 0) */
export function Marked({ text, at, len }: { text: string; at: number; len: number }) {
  const chars = Array.from(text);
  if (at < 0) return <>{text}</>;
  return (
    <>
      {chars.slice(0, at).join('')}
      <mark>{chars.slice(at, at + len).join('')}</mark>
      {chars.slice(at + len).join('')}
    </>
  );
}

export function SearchResults({ query, found, problem, listing, openId }: { query: string; found: Found[] | null; problem: string | null; listing: Listing | null; openId: string | null }) {
  const words = query.trim();
  return (
    <section aria-label="Search results">
      <h2 className="side-heading" aria-live="polite">
        {!longEnough(words) ? 'Keep typing' : found === null ? 'Searching\u2026' : found.length === 0 ? 'Nothing found' : found.length === 1 ? 'Found in 1 meeting' : `Found in ${found.length} meetings`}
      </h2>
      {problem && <p className="side-problem">{problem}</p>}
      {found && found.length === 0 && <p className="side-note">No title, transcript or note holds &ldquo;{words}&rdquo;.</p>}
      <ul style={{ listStyle: 'none', margin: 0, padding: 0 }}>
        {found?.map((f) => {
          const folder = listing?.folders.find((x) => x.id === f.folder_id);
          const t = f.snippet?.start;
          const shown = listRow(f);
          const href = `/meeting/?id=${encodeURIComponent(f.id)}${!f.in_title && t != null ? `&t=${Math.floor(t)}` : ''}`;
          return (
            <li key={f.id}>
              <Link href={href} className="meeting-row found-row" aria-current={openId === f.id ? 'page' : undefined}>
                <span className="title">
                  <Marked text={f.in_title ? f.title : shown.name} at={f.in_title ? findFolded(f.title, words) : -1} len={Array.from(words).length} />
                </span>
                <span className="when">
                  {folder && <LeafMark size={11} colour={leafColour(folder.leaf)} vein={false} />}
                  {[shown.when, folder?.name, f.lines > 1 ? `${f.lines} lines` : null, f.in_notes && !f.lines ? 'My notes' : null].filter(Boolean).join(' \u00b7 ')}
                </span>
                {f.snippet && (
                  <span className="found-line">
                    <Marked text={f.snippet.text} at={f.snippet.at} len={f.snippet.len} />
                  </span>
                )}
              </Link>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

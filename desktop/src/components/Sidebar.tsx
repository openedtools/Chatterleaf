'use client';

// The sidebar: the app's name and leaf, Home, the folders, and the meetings in the chosen folder,
// newest first. The open meeting sits on a soft sage highlight.

import Link from 'next/link';
import { usePathname, useSearchParams } from 'next/navigation';
import { useLibrary } from './Library';
import { useRecorder } from './Recorder';
import { clock } from '@/lib/recording';
import { FolderIcon, GearIcon, HomeIcon, PeopleIcon, StackIcon } from './Icons';
import { LeafMark, SidebarEdge } from './Paper';
import { length, shortDate } from '@/lib/format';

export function Sidebar() {
  const { status, listing, folder, setFolder } = useLibrary();
  const path = usePathname();
  const params = useSearchParams();
  const openId = path.startsWith('/meeting') ? params.get('id') : null;
  const meetings = (listing?.meetings ?? []).filter((m) => folder === null || m.folder_id === folder);
  const chosen = listing?.folders.find((f) => f.id === folder);
  const { live } = useRecorder();

  return (
    <nav className="sidebar" aria-label="Library">
      <div className="grain" aria-hidden="true" />
      <SidebarEdge />
      <div className="sidebar-scroll">
        <Link href="/" className="brand">
          <LeafMark size={34} />
          <span>
            <span className="brand-name" style={{ display: 'block' }}>Chatterleaf</span>
            <span className="brand-sub">Private meeting recorder</span>
          </span>
        </Link>

        <Link href="/" className="row" aria-current={path === '/' ? 'page' : undefined}>
          <HomeIcon />
          Home
        </Link>
        {live && (
          <Link href="/record/" className="row recording-row" aria-current={path.startsWith('/record') ? 'page' : undefined}>
            <span className={`float-dot${live.phase === 'paused' ? ' paused' : ''}`} aria-hidden="true" style={{ margin: '0 4px' }} />
            {live.phase === 'paused' ? 'Paused' : 'Recording'}
            <span className="count">{clock(live.seconds)}</span>
          </Link>
        )}
        <Link href="/people/" className="row" aria-current={path.startsWith('/people') ? 'page' : undefined}>
          <PeopleIcon />
          People
        </Link>
        <Link href="/settings/" className="row" aria-current={path.startsWith('/settings') ? 'page' : undefined}>
          <GearIcon />
          Settings
        </Link>

        <h2 className="side-heading">Folders</h2>
        <button type="button" className="row" aria-pressed={folder === null} onClick={() => setFolder(null)}>
          <StackIcon />
          All meetings
          {listing && <span className="count">{listing.meetings.length}</span>}
        </button>
        {listing?.folders.map((f) => (
          <button key={f.id} type="button" className="row" aria-pressed={folder === f.id} onClick={() => setFolder(f.id)}>
            <FolderIcon />
            <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{f.name}</span>
            <span className="count">{listing.meetings.filter((m) => m.folder_id === f.id).length}</span>
          </button>
        ))}

        <div className="side-rule" />
        <h2 className="side-heading">{chosen ? chosen.name : 'Recent meetings'}</h2>
        {status && !status.ready && <p className="side-note">{status.problem}</p>}
        {listing && meetings.length === 0 && <p className="side-note">No meetings here yet.</p>}
        <ul style={{ listStyle: 'none', margin: 0, padding: 0 }}>
          {meetings.map((m) => (
            <li key={m.id}>
              <Link href={`/meeting/?id=${encodeURIComponent(m.id)}`} className="meeting-row" aria-current={openId === m.id ? 'page' : undefined}>
                <span className="title">{m.title}</span>
                <span className="when">{[shortDate(m.created_at), length(m.length_s)].filter(Boolean).join(' \u00b7 ')}</span>
              </Link>
            </li>
          ))}
        </ul>
      </div>
      <div className="side-foot">Chatterleaf 0.1.0, preview</div>
    </nav>
  );
}

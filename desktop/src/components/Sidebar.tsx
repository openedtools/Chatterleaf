'use client';

// The sidebar: the app's name and leaf, Home, the folders, and the meetings in the chosen folder,
// newest first. The open meeting sits on a soft sage highlight.
//
// Folders (AE5): each is a small paper leaf in its colour. "+" beside "Folders" makes one; a
// folder's own "+" starts a new meeting in it and its "..." renames or deletes it, right there in
// the list. A meeting dragged from the list onto a folder lights the folder up and files it there
// (the folder never opens); dropped on "All meetings" it leaves its folder; Escape cancels.

import Link from 'next/link';
import { usePathname, useRouter, useSearchParams } from 'next/navigation';
import { useCallback, useEffect, useRef, useState, type FormEvent } from 'react';
import { createPortal } from 'react-dom';
import { leafColour, useLibrary } from './Library';
import { useRecorder } from './Recorder';
import { clock } from '@/lib/recording';
import { createFolder, deleteFolder, problemText, renameFolder } from '@/lib/api';
import { GearIcon, HomeIcon, MoreIcon, PeopleIcon, PlusIcon, StackIcon } from './Icons';
import { LeafMark, SidebarEdge } from './Paper';
import { Menu } from './Menu';
import { folderItems } from './Handoff';
import { SearchField, SearchResults, useSidebarSearch } from './SidebarSearch';
import { length, shortDate } from '@/lib/format';
import type { Folder, MeetingRow } from '@/lib/types';
import { AppVersion } from './AppVersion';
// AE6: New meeting, each meeting's menu, and the sidebar's width
import { MeetingListItem, NewMeetingRow, SidebarResizer, useNewMeeting } from './MeetingActions';

/** Where a dragged meeting would land: a folder's id, or "all" for no folder */
type Target = string;
type Drag = { id: string; title: string; from: string | null; x: number; y: number; over: Target | null };

/** How far the pointer moves before a press on a meeting becomes a drag */
const DRAG_START = 5;

function useMeetingDrag(drop: (meeting: Drag, target: Target) => void) {
  const [drag, setDrag] = useState<Drag | null>(null);
  const pressed = useRef<{ row: MeetingRow; x: number; y: number } | null>(null);
  const current = useRef<Drag | null>(null);
  /** Set while the click that ends a drag arrives, so the meeting does not open */
  const swallow = useRef(false);

  const set = (d: Drag | null) => {
    current.current = d;
    setDrag(d);
  };

  const end = useCallback(() => {
    pressed.current = null;
    if (current.current) {
      swallow.current = true;
      window.setTimeout(() => (swallow.current = false), 0);
    }
    set(null);
  }, []);

  useEffect(() => {
    const move = (e: PointerEvent) => {
      const p = pressed.current;
      if (!p) return;
      if (!current.current && Math.hypot(e.clientX - p.x, e.clientY - p.y) < DRAG_START) return;
      const under = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>('[data-drop]');
      set({ id: p.row.id, title: p.row.title, from: p.row.folder_id, x: e.clientX, y: e.clientY, over: under?.dataset.drop ?? null });
    };
    const up = () => {
      const d = current.current;
      if (d?.over) drop(d, d.over);
      end();
    };
    const key = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && (current.current || pressed.current)) {
        e.preventDefault();
        end();
      }
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
    window.addEventListener('pointercancel', end);
    window.addEventListener('keydown', key);
    return () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
      window.removeEventListener('pointercancel', end);
      window.removeEventListener('keydown', key);
    };
  }, [drop, end]);

  const press = (row: MeetingRow) => (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    pressed.current = { row, x: e.clientX, y: e.clientY };
  };
  const click = (e: React.MouseEvent) => {
    if (swallow.current) {
      e.preventDefault();
      swallow.current = false;
    }
  };
  return { drag, press, click };
}

/** A folder's name typed in place: Enter keeps it, Escape leaves it as it was */
function NameField({ label, initial, onSave, onCancel }: { label: string; initial: string; onSave: (name: string) => Promise<string | null>; onCancel: () => void }) {
  const [name, setName] = useState(initial);
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (busy) return;
    setBusy(true);
    const why = await onSave(name);
    setBusy(false);
    setProblem(why);
  };
  return (
    <form className="folder-name-form" onSubmit={(e) => void submit(e)}>
      <input
        autoFocus
        aria-label={label}
        value={name}
        maxLength={80}
        onChange={(e) => {
          setName(e.target.value);
          setProblem(null);
        }}
        onKeyDown={(e) => {
          if (e.key === 'Escape') {
            e.preventDefault();
            onCancel();
          }
        }}
        onFocus={(e) => e.target.select()}
      />
      {problem && (
        <p className="side-problem" role="alert">
          {problem}
        </p>
      )}
    </form>
  );
}

function FolderRow({ folder, count, chosen, over, onChoose, onNewMeeting, onChanged }: {
  folder: Folder;
  count: number;
  chosen: boolean;
  over: boolean;
  onChoose: () => void;
  onNewMeeting: () => void;
  onChanged: (said: string) => Promise<void>;
}) {
  const [mode, setMode] = useState<'show' | 'rename' | 'delete'>('show');
  const [problem, setProblem] = useState<string | null>(null);
  const { listing } = useLibrary();
  if (mode === 'rename')
    return (
      <NameField
        label={`New name for ${folder.name}`}
        initial={folder.name}
        onCancel={() => setMode('show')}
        onSave={async (name) => {
          try {
            const f = await renameFolder(folder.id, name);
            setMode('show');
            await onChanged(`Renamed to ${f.name}.`);
            return null;
          } catch (e) {
            return problemText(e);
          }
        }}
      />
    );
  return (
    <div className="folder-row" data-drop={folder.id} data-over={over || undefined}>
      <button type="button" className="row" aria-pressed={chosen} onClick={onChoose}>
        <LeafMark size={15} colour={leafColour(folder.leaf)} vein={false} />
        <span className="folder-name">{folder.name}</span>
        <span className="count">{count}</span>
      </button>
      <span className="folder-actions">
        <button type="button" className="folder-action folder-new" aria-label={`New meeting in ${folder.name}`} title="New meeting in this folder" onClick={onNewMeeting}>
          <PlusIcon />
        </button>
        <Menu
          label={`${folder.name} folder`}
          className="folder-action folder-more"
          align="right"
          button={<MoreIcon />}
          items={[
            { key: 'rename', label: 'Rename', onChoose: () => setMode('rename') },
            { key: 'delete', label: 'Delete folder', onChoose: () => setMode('delete') },
            // AE5b: the folder's meetings for an AI, copied or saved
            ...folderItems(folder, (listing?.meetings ?? []).filter((m) => m.folder_id === folder.id).map((m) => m.id)),
          ]}
        />
      </span>
      {mode === 'delete' && (
        <div className="side-ask" role="group" aria-label={`Delete ${folder.name}?`}>
          <p>
            Delete &ldquo;{folder.name}&rdquo;?{' '}
            {count === 0 ? 'It is empty.' : count === 1 ? 'Its meeting stays, in no folder.' : `Its ${count} meetings stay, in no folder.`}
          </p>
          <div className="buttons">
            <button
              type="button"
              className="settings-button"
              onClick={async () => {
                try {
                  await deleteFolder(folder.id);
                  setMode('show');
                  await onChanged(`Deleted ${folder.name}.`);
                } catch (e) {
                  setProblem(problemText(e));
                }
              }}
            >
              Delete folder
            </button>
            <button type="button" className="quiet-button" autoFocus onClick={() => setMode('show')}>
              Keep it
            </button>
          </div>
          {problem && (
            <p className="side-problem" role="alert">
              {problem}
            </p>
          )}
        </div>
      )}
    </div>
  );
}

export function Sidebar() {
  const { status, listing, folder, setFolder, reload, fileMeeting } = useLibrary();
  const path = usePathname();
  const params = useSearchParams();
  const router = useRouter();
  const openId = path.startsWith('/meeting') ? params.get('id') : null;
  const meetings = (listing?.meetings ?? []).filter((m) => folder === null || m.folder_id === folder);
  const chosen = listing?.folders.find((f) => f.id === folder);
  const { live } = useRecorder();
  const [making, setMaking] = useState(false);
  const search = useSidebarSearch();
  const newMeeting = useNewMeeting();
  const [said, setSaid] = useState<string | null>(null);

  useEffect(() => {
    if (!said) return;
    const t = window.setTimeout(() => setSaid(null), 5000);
    return () => window.clearTimeout(t);
  }, [said]);

  // Command (or Control) and comma opens Settings, as in most Mac apps
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && !e.altKey && !e.shiftKey && e.key === ',') {
        e.preventDefault();
        router.push('/settings/');
      }
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [router]);

  // The chosen folder was deleted: show every meeting
  useEffect(() => {
    if (listing && folder && !listing.folders.some((f) => f.id === folder)) setFolder(null);
  }, [listing, folder, setFolder]);

  const drop = useCallback(
    (d: Drag, target: Target) => {
      const to = target === 'all' ? null : target;
      if (to === d.from) return;
      const name = to ? listing?.folders.find((f) => f.id === to)?.name : null;
      fileMeeting(d.id, to)
        .then(() => setSaid(to ? `Moved \u201c${d.title}\u201d to ${name}.` : `\u201c${d.title}\u201d is in no folder now.`))
        .catch((e) => setSaid(problemText(e)));
    },
    [fileMeeting, listing],
  );
  const { drag, press, click } = useMeetingDrag(drop);

  const changed = async (text: string) => {
    await reload();
    setSaid(text);
  };

  return (
    <nav className="sidebar" aria-label="Library" data-dragging={drag ? true : undefined}>
      <div className="grain" aria-hidden="true" />
      <SidebarEdge />
      <SidebarResizer />
      <div className="sidebar-scroll">
        <Link href="/" className="brand">
          <LeafMark size={34} />
          <span>
            <span className="brand-name" style={{ display: 'block' }}>Chatterleaf</span>
            <span className="brand-sub">Private meeting recorder</span>
          </span>
        </Link>

        {listing && <SearchField query={search.query} setQuery={search.setQuery} />}
        <Link href="/" className="row" aria-current={path === '/' ? 'page' : undefined}>
          <HomeIcon />
          Home
        </Link>
        {listing && <NewMeetingRow />}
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

        <div className="side-heading-row">
          <h2 className="side-heading">Folders</h2>
          {listing && (
            <button type="button" className="folder-action" aria-label="New folder" title="New folder" onClick={() => setMaking(true)}>
              <PlusIcon />
            </button>
          )}
        </div>
        <div className="folder-row" data-drop="all" data-over={drag?.over === 'all' || undefined}>
          <button type="button" className="row" aria-pressed={folder === null} onClick={() => setFolder(null)}>
            <StackIcon />
            All meetings
            {listing && <span className="count">{listing.meetings.length}</span>}
          </button>
        </div>
        {listing?.folders.map((f) => (
          <FolderRow
            key={f.id}
            folder={f}
            count={listing.meetings.filter((m) => m.folder_id === f.id).length}
            chosen={folder === f.id}
            over={drag?.over === f.id}
            onChoose={() => setFolder(f.id)}
            onNewMeeting={() => void newMeeting.make(f.id)}
            onChanged={changed}
          />
        ))}
        {making && (
          <NameField
            label="New folder name"
            initial=""
            onCancel={() => setMaking(false)}
            onSave={async (name) => {
              try {
                const f = await createFolder(name);
                setMaking(false);
                await changed(`Made ${f.name}.`);
                return null;
              } catch (e) {
                return problemText(e);
              }
            }}
          />
        )}
        <p className="side-said" role="status">
          {said}
        </p>

        <div className="side-rule" />
        {search.searching ? (
          <SearchResults query={search.query} found={search.found} problem={search.problem} listing={listing} openId={openId} />
        ) : (
          <>
            <h2 className="side-heading" data-drop={chosen ? undefined : 'all'} data-over={(!chosen && drag?.over === 'all') || undefined}>
              {chosen ? chosen.name : 'Recent meetings'}
            </h2>
            {status && !status.ready && <p className="side-note">{status.problem}</p>}
            {listing && meetings.length === 0 && <p className="side-note">No meetings here yet.</p>}
            <ul style={{ listStyle: 'none', margin: 0, padding: 0 }}>
              {meetings.map((m) => (
                <li key={m.id}>
                  <MeetingListItem
                    row={m}
                    open={openId === m.id}
                    onSaid={setSaid}
                    link={(extra) => (
                      <Link
                        href={`/meeting/?id=${encodeURIComponent(m.id)}`}
                        className="meeting-row"
                        aria-current={openId === m.id ? 'page' : undefined}
                        draggable={false}
                        data-dragged={drag?.id === m.id || undefined}
                        onPointerDown={press(m)}
                        onClick={click}
                        {...extra}
                      >
                        <span className="title">{m.title}</span>
                        <span className="when">{[shortDate(m.created_at), length(m.length_s)].filter(Boolean).join(' \u00b7 ')}</span>
                      </Link>
                    )}
                  />
                </li>
              ))}
            </ul>
          </>
        )}
      </div>
      <div className="side-foot">
        <AppVersion />
      </div>
      {drag &&
        createPortal(
          <div className="drag-slip" aria-hidden="true" style={{ left: drag.x + 12, top: drag.y + 8 }}>
            {drag.title}
          </div>,
          document.body,
        )}
    </nav>
  );
}

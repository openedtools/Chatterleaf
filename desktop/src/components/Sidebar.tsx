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
import { useCallback, useEffect, useRef, useState, type FormEvent, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { leafColour, useLibrary } from './Library';
import { useRecorder } from './Recorder';
import { clock, phaseName } from '@/lib/recording';
import { createFolder, deleteFolder, markdownOn, problemText, renameFolder, showFolderFiles } from '@/lib/api';
import { GearIcon, HomeIcon, MoreIcon, PanelIcon, PeopleIcon, PlusIcon, PromiseIcon, StackIcon } from './Icons';
import { LeafMark, SidebarEdge } from './Paper';
import { Menu } from './Menu';
import { PaperScrap } from './PaperScrap';
import { folderItems, say } from './Handoff';
import { SearchField, SearchResults, useSidebarSearch } from './SidebarSearch';
import { length } from '@/lib/format';
import { isFindKey, showInFiles } from '@/lib/keys';
import { listRow } from '@/lib/listRow';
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

function FolderRow({ folder, count, chosen, over, exported, onChoose, onNewMeeting, onChanged }: {
  folder: Folder;
  count: number;
  chosen: boolean;
  over: boolean;
  /** The Markdown export is on, so the folder has files to show (parity, Folders) */
  exported: boolean;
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
            ...(exported ? [{ key: 'files', label: showInFiles(), onChoose: () => void showFolderFiles(folder.id).catch((e) => say(problemText(e))) }] : []),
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

export function Sidebar({ folded, onFold }: { folded: boolean; onFold: (on: boolean) => void }) {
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

  // Whether folders have files to show may change in Settings, so it is asked on each page
  const [exported, setExported] = useState(false);
  const ready = status?.ready ?? false;
  useEffect(() => {
    if (!ready) return;
    let on = true;
    markdownOn()
      .then((yes) => on && setExported(yes === true))
      .catch(() => on && setExported(false));
    return () => {
      on = false;
    };
  }, [path, ready]);

  // Folding and unfolding keep the keyboard on the button that did it; the find keys unfold and
  // go to the search field
  const foldButton = useRef<HTMLButtonElement>(null);
  const [after, setAfter] = useState<'button' | 'search' | null>(null);
  const fold = (on: boolean) => {
    setAfter('button');
    onFold(on);
  };
  useEffect(() => {
    if (after === 'button') foldButton.current?.focus();
  }, [after, folded]);
  useEffect(() => {
    if (!folded || path.startsWith('/settings')) return;
    const key = (e: KeyboardEvent) => {
      if (!isFindKey(e)) return;
      e.preventDefault();
      setAfter('search');
      onFold(false);
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [folded, path, onFold]);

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

  if (folded) {
    const at = (href: string) => (href === '/' ? path === '/' : path.startsWith(href.slice(0, -1)));
    const icon = (href: string, name: string, picture: ReactNode) => (
      <Link href={href} className="row" aria-label={name} title={name} aria-current={at(href) ? 'page' : undefined}>
        {picture}
      </Link>
    );
    return (
      <nav className="sidebar sidebar-folded" aria-label="Library">
        <div className="grain" aria-hidden="true" />
        <SidebarEdge />
        <div className="folded-rows">
          <span className="folded-leaf">
            <LeafMark size={28} />
          </span>
          <button ref={foldButton} type="button" className="row" aria-label="Show meeting list" title="Show meeting list" onClick={() => fold(false)}>
            <PanelIcon />
          </button>
          {icon('/', 'Home', <HomeIcon />)}
          {listing && <NewMeetingRow folded />}
          {live && icon('/record/', `${phaseName(live.phase)}, ${clock(live.seconds)}`, <span className={`float-dot${live.phase === 'paused' ? ' paused' : ''}`} aria-hidden="true" />)}
          {icon('/people/', 'People', <PeopleIcon />)}
          {icon('/promises/', 'Promises', <PromiseIcon />)}
        </div>
        <div className="folded-foot">{icon('/settings/', 'Settings', <GearIcon />)}</div>
      </nav>
    );
  }

  return (
    <nav className="sidebar" aria-label="Library" data-dragging={drag ? true : undefined}>
      <div className="grain" aria-hidden="true" />
      <SidebarEdge />
      <SidebarResizer />
      <div className="sidebar-scroll">
        <button ref={foldButton} type="button" className="folder-action side-fold" aria-label="Hide meeting list" title="Hide meeting list" onClick={() => fold(true)}>
          <PanelIcon />
        </button>
        <Link href="/" className="brand">
          <LeafMark size={34} />
          <span>
            <span className="brand-name" style={{ display: 'block' }}>Chatterleaf</span>
            <span className="brand-sub">Private meeting recorder</span>
          </span>
        </Link>

        {listing && <SearchField query={search.query} setQuery={search.setQuery} focusNow={after === 'search'} />}
        <Link href="/" className="row" aria-current={path === '/' ? 'page' : undefined}>
          <HomeIcon />
          Home
        </Link>
        {listing && <NewMeetingRow />}
        {live && (
          <Link href="/record/" className="row recording-row" aria-current={path.startsWith('/record') ? 'page' : undefined}>
            <span className={`float-dot${live.phase === 'paused' ? ' paused' : ''}`} aria-hidden="true" style={{ margin: '0 4px' }} />
            {phaseName(live.phase)}
            <span className="count">{clock(live.seconds)}</span>
          </Link>
        )}
        <Link href="/people/" className="row" aria-current={path.startsWith('/people') ? 'page' : undefined}>
          <PeopleIcon />
          People
        </Link>
        <Link href="/promises/" className="row" aria-current={path.startsWith('/promises') ? 'page' : undefined}>
          <PromiseIcon />
          Promises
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
            exported={exported}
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
            {listing && meetings.length === 0 && (
              <div className="side-empty">
                <PaperScrap width={120} seed={2} />
                <p className="side-note">No meetings here yet.</p>
              </div>
            )}
            <ul style={{ listStyle: 'none', margin: 0, padding: 0 }}>
              {meetings.map((m) => {
                const shown = listRow(m);
                const inFolder = listing?.folders.find((f) => f.id === m.folder_id);
                return (
                  <li key={m.id}>
                    <MeetingListItem
                      row={m}
                      open={openId === m.id}
                      onSaid={setSaid}
                      link={(extra) => (
                        <Link
                          href={`/meeting/?id=${encodeURIComponent(m.id)}`}
                          className="meeting-row leaf-row"
                          // The leaf's colour in words, and the saved name where the list shortens it
                          title={[shown.name === m.title ? null : m.title, inFolder?.name].filter(Boolean).join(' \u00b7 ') || undefined}
                          aria-current={openId === m.id ? 'page' : undefined}
                          draggable={false}
                          data-dragged={drag?.id === m.id || undefined}
                          onPointerDown={press(m)}
                          onClick={click}
                          {...extra}
                        >
                          <LeafMark size={15} colour={leafColour(inFolder?.leaf)} vein={false} />
                          <span className="title">{shown.name}</span>
                          <span className="when">{[shown.when, length(m.length_s)].filter(Boolean).join(' \u00b7 ')}</span>
                        </Link>
                      )}
                    />
                  </li>
                );
              })}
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

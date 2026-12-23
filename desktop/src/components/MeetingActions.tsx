'use client';

// Meetings in the sidebar (plan AE6): New meeting (opens My notes ready to type), and on each
// meeting a menu by its "..." button, a right click or the keyboard's menu key: rename it right
// there in the list, copy or save it for an AI, delete it after a yes. Also the sidebar's width,
// dragged at its edge or moved with the arrow keys, kept on this computer.

import { useRouter } from 'next/navigation';
import { useCallback, useEffect, useRef, useState, type FormEvent, type ReactNode } from 'react';
import { useLibrary } from './Library';
import { Menu } from './Menu';
import { MoreIcon } from './Icons';
import { meetingItems, say } from './Handoff';
import { addAttendee } from '@/lib/typed';
import { createMeeting, deleteMeeting, problemText, renameMeeting, suggestName } from '@/lib/api';
import { clamp, defaultMeetingTitle, forgetFresh, forKey, keep, markFresh, readKept, SIDEBAR } from '@/lib/meetings';
import { isNewKey, onMac } from '@/lib/keys';
import type { MeetingRow } from '@/lib/types';

/** Makes a meeting with no recording (in `folder` when given, with `people` there) and opens it,
 *  My notes ready */
export function useNewMeeting() {
  const { addMeeting } = useLibrary();
  const router = useRouter();
  const [busy, setBusy] = useState(false);
  const make = useCallback(
    async (folder: string | null = null, people: string[] = []) => {
      if (busy) return;
      setBusy(true);
      const title = defaultMeetingTitle();
      try {
        const made = await createMeeting(title, folder);
        markFresh(made.meeting.id, title);
        addMeeting(made.meeting);
        if (made.problem) say(made.problem);
        try {
          for (const name of people) await addAttendee(made.meeting.id, name);
        } catch (e) {
          say(`Who is there could not be kept: ${problemText(e)}`);
        }
        router.push(`/meeting/?id=${encodeURIComponent(made.meeting.id)}&new=1`);
      } catch (e) {
        say(`A new meeting could not be started: ${problemText(e)}`);
      } finally {
        setBusy(false);
      }
    },
    [addMeeting, busy, router],
  );
  return { make, busy };
}

/** A meeting's name typed in place: Enter keeps it, and so does going elsewhere (`left`); Escape
 *  leaves it as it was */
export function RenameField({ row, onDone }: { row: MeetingRow; onDone: (said: string | null, left?: boolean) => void }) {
  const { renameMeeting: showName } = useLibrary();
  const [name, setName] = useState(row.title);
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // Parity: a name from the meeting's words, put in the field for the person to keep or change
  const [thinking, setThinking] = useState(false);
  const field = useRef<HTMLInputElement>(null);
  const typed = useRef(false);
  const suggest = async () => {
    if (thinking) return;
    setThinking(true);
    setProblem(null);
    typed.current = false;
    try {
      const found = await suggestName(row.id);
      // What was typed meanwhile is the person's, and stays
      if (!typed.current) {
        setName(found);
        requestAnimationFrame(() => field.current?.select());
      }
    } catch (err) {
      setProblem(problemText(err));
    } finally {
      setThinking(false);
    }
  };
  const over = useRef(false);
  const submit = async (e: FormEvent | null) => {
    e?.preventDefault();
    const left = !e;
    if (busy || over.current) return;
    if (name.trim() === row.title || (left && !name.trim())) return onDone(null, left);
    setBusy(true);
    try {
      const kept = await renameMeeting(row.id, name);
      showName(row.id, kept);
      // A renamed meeting is no longer an empty new one
      forgetFresh(row.id);
      over.current = true;
      onDone(`Renamed to \u201c${kept}\u201d.`, left);
    } catch (err) {
      setProblem(problemText(err));
      setBusy(false);
    }
  };
  return (
    <form
      className="folder-name-form meeting-name-form"
      onSubmit={(e) => void submit(e)}
      onBlur={(e) => {
        // The form's own button, or another app in front, is not going elsewhere
        if (e.currentTarget.contains(e.relatedTarget) || document.activeElement === e.target) return;
        void submit(null);
      }}
    >
      <input
        ref={field}
        autoFocus
        aria-label={`New name for ${row.title}`}
        value={name}
        maxLength={300}
        onChange={(e) => {
          setName(e.target.value);
          typed.current = true;
          setProblem(null);
        }}
        onKeyDown={(e) => {
          if (e.key === 'Escape') {
            e.preventDefault();
            over.current = true;
            onDone(null);
          }
        }}
        onFocus={(e) => e.target.select()}
      />
      <button type="button" className="text-link suggest-name" onMouseDown={(e) => e.preventDefault()} disabled={thinking} onClick={() => void suggest()}>
        {thinking ? 'Reading the meeting\u2026' : 'Suggest a name'}
      </button>
      {problem && (
        <p className="side-problem" role="alert">
          {problem}
        </p>
      )}
    </form>
  );
}

/** What the row's link needs so a right click or the menu key opens the menu */
type LinkExtra = { onContextMenu: (e: React.MouseEvent) => void; onKeyDown: (e: React.KeyboardEvent) => void };

/** One meeting in the list with its menu; `link` is the row itself (it opens the meeting) */
export function MeetingListItem({ row, open, link, onSaid }: { row: MeetingRow; open: boolean; link: (extra: LinkExtra) => ReactNode; onSaid: (text: string) => void }) {
  const { dropMeeting } = useLibrary();
  const router = useRouter();
  const [mode, setMode] = useState<'show' | 'rename' | 'delete'>('show');
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const holder = useRef<HTMLSpanElement>(null);
  const item = useRef<HTMLDivElement>(null);
  const ask = useRef<HTMLDivElement>(null);
  // Where the keyboard goes back to once a question or a rename is done
  const [backToRow, setBackToRow] = useState(false);
  useEffect(() => {
    if (!backToRow || mode !== 'show') return;
    setBackToRow(false);
    item.current?.querySelector<HTMLElement>('.meeting-row')?.focus();
  }, [backToRow, mode]);
  useEffect(() => {
    if (mode === 'delete') ask.current?.scrollIntoView({ block: 'nearest' });
  }, [mode]);
  const closeAsk = () => {
    setMode('show');
    setProblem(null);
    setBackToRow(true);
  };
  const openMenu = () => holder.current?.querySelector<HTMLButtonElement>('button[aria-haspopup]')?.click();

  const remove = async () => {
    if (busy) return;
    setBusy(true);
    setProblem(null);
    try {
      const how = await deleteMeeting(row.id);
      // The keyboard moves on to the next meeting (or the one before, or New meeting)
      const li = item.current?.closest('li');
      const near = (li?.nextElementSibling ?? li?.previousElementSibling)?.querySelector<HTMLElement>('.meeting-row') ?? document.querySelector<HTMLElement>('.new-meeting-row');
      forgetFresh(row.id);
      dropMeeting(row.id);
      requestAnimationFrame(() => near?.focus());
      if (open) router.push('/');
      onSaid(
        how === 'gone'
          ? `Deleted \u201c${row.title}\u201d: its notes, transcript, summary and recording.`
          : how === 'waiting'
            ? `\u201c${row.title}\u201d is being deleted. A recording file is in use; it goes once the file is free, at the latest the next time the app starts.`
            : `Deleted \u201c${row.title}\u201d. Its recording is outside your recordings folder, so it was left where it is: ${how.kept.join(', ')}`,
      );
    } catch (e) {
      setProblem(problemText(e));
      setBusy(false);
    }
  };

  if (mode === 'rename')
    return (
      <RenameField
        row={row}
        onDone={(said, left) => {
          setMode('show');
          if (!left) setBackToRow(true);
          if (said) onSaid(said);
        }}
      />
    );
  return (
    <div className="meeting-item" ref={item}>
      {link({
        onContextMenu: (e) => {
          e.preventDefault();
          openMenu();
        },
        onKeyDown: (e) => {
          // The keyboard's menu key, or Shift F10, as anywhere on the Mac and Windows
          if (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) {
            e.preventDefault();
            openMenu();
          }
        },
      })}
      <span className="meeting-more" ref={holder}>
        <Menu
          label={`More for ${row.title}`}
          className="folder-action"
          align="right"
          button={<MoreIcon />}
          items={[
            { key: 'rename', label: 'Rename', onChoose: () => setMode('rename') },
            ...meetingItems(row),
            { key: 'delete', label: 'Delete', onChoose: () => setMode('delete') },
          ]}
        />
      </span>
      {mode === 'delete' && (
        <div
          className="side-ask"
          role="group"
          aria-label={`Delete ${row.title}?`}
          ref={ask}
          onKeyDown={(e) => {
            if (e.key === 'Escape') {
              e.preventDefault();
              closeAsk();
            }
          }}
        >
          <p>Delete &ldquo;{row.title}&rdquo;? Its notes, transcript, summary and recording are removed from this computer. This cannot be undone.</p>
          <div className="buttons">
            <button type="button" className="settings-button" disabled={busy} onClick={() => void remove()}>
              Delete meeting
            </button>
            <button type="button" className="quiet-button" autoFocus onClick={closeAsk}>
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

/** The sidebar's edge: drag it, or focus it and use the arrow keys; a double click puts it back */
export function SidebarResizer() {
  const [width, setWidth] = useState(SIDEBAR.start);
  const self = useRef<HTMLDivElement>(null);
  const moved = useRef(false);
  const fit = (n: number) => Math.min(clamp(SIDEBAR, n), Math.max(SIDEBAR.least, Math.floor(window.innerWidth / 2)));
  const apply = (n: number) => {
    setWidth(n);
    document.documentElement.style.setProperty('--sidebar-width', `${n}px`);
  };
  useEffect(() => {
    apply(fit(readKept(SIDEBAR)));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const set = (n: number) => {
    const w = fit(n);
    apply(w);
    keep(SIDEBAR, w);
  };
  return (
    <div
      ref={self}
      className="side-resize"
      role="separator"
      aria-orientation="vertical"
      aria-label="Resize sidebar"
      aria-valuemin={SIDEBAR.least}
      aria-valuemax={SIDEBAR.most}
      aria-valuenow={width}
      title="Drag to resize. Double-click to reset."
      tabIndex={0}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        e.preventDefault();
        moved.current = false;
        e.currentTarget.setPointerCapture(e.pointerId);
      }}
      onPointerMove={(e) => {
        if (!e.currentTarget.hasPointerCapture(e.pointerId)) return;
        const left = self.current?.parentElement?.getBoundingClientRect().left ?? 0;
        moved.current = true;
        apply(fit(e.clientX - left));
      }}
      onPointerUp={(e) => {
        e.currentTarget.releasePointerCapture(e.pointerId);
        // A plain click changes nothing
        if (moved.current) keep(SIDEBAR, width);
      }}
      onKeyDown={(e) => {
        const next = forKey(SIDEBAR, width, e.key);
        if (next == null) return;
        e.preventDefault();
        set(next);
      }}
      onDoubleClick={() => set(SIDEBAR.start)}
    />
  );
}

/** "New meeting" at the top of the sidebar; `folded`, only its icon shows */
export function NewMeetingRow({ folded = false }: { folded?: boolean }) {
  const { make, busy } = useNewMeeting();
  // Command and N on a Mac, Control and N elsewhere
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (!isNewKey(e) || e.repeat) return;
      e.preventDefault();
      // A name being typed is kept first
      (document.activeElement as HTMLElement | null)?.blur();
      void make(null);
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [make]);
  return (
    <button type="button" className="row new-meeting-row" aria-label={folded ? 'New meeting' : undefined} title={onMac() ? 'New meeting (\u2318N)' : 'New meeting (Ctrl N)'} disabled={busy} onClick={() => void make(null)}>
      <NotesPlus />
      {!folded && 'New meeting'}
    </button>
  );
}

const NotesPlus = () => (
  <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <path d="M9.5 2.5H4a1 1 0 0 0-1 1v9a1 1 0 0 0 1 1h8a1 1 0 0 0 1-1V7" />
    <path d="M12 1.8v4M10 3.8h4" />
    <path d="M5.5 8h4M5.5 10.5h3" />
  </svg>
);

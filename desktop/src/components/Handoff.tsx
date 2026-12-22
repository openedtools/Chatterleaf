'use client';

// Copies and exports (plan AE5b): the transcript copied with the person's choices, notes and
// transcript for another AI, and whole meetings or folders for an AI to read, copied or saved as
// Markdown. What happened is said in a short note at the foot of the window.

import { withoutPictures } from '@/lib/parity-recording';
import { useEffect, useId, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { getMeeting, problemText } from '@/lib/api';
import {
  bundle,
  copiedNote,
  exampleLine,
  forAnotherAI,
  meetingFileName,
  cleanName,
  readCopyOptions,
  transcriptText,
  wordCount,
  writeCopyOptions,
  type CopyOptions,
} from '@/lib/copying';
import { getNotes } from '@/lib/notes';
import type { Folder, Meeting } from '@/lib/types';
import type { MenuItem } from './Menu';

const SAID = 'chatterleaf:said';

/** Says something briefly at the foot of the window */
export function say(text: string) {
  window.dispatchEvent(new CustomEvent(SAID, { detail: text }));
}

export function Said() {
  const [text, setText] = useState<string | null>(null);
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const said = (e: Event) => {
      setText((e as CustomEvent<string>).detail);
      clearTimeout(timer);
      timer = setTimeout(() => setText(null), 6000);
    };
    window.addEventListener(SAID, said);
    return () => {
      clearTimeout(timer);
      window.removeEventListener(SAID, said);
    };
  }, []);
  return (
    <p className="said" role="status" hidden={!text}>
      {text}
    </p>
  );
}

export async function copyText(text: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    // An older webview: through a hidden field
    const field = document.createElement('textarea');
    field.value = text;
    field.style.position = 'fixed';
    field.style.opacity = '0';
    document.body.appendChild(field);
    field.select();
    const ok = document.execCommand('copy');
    field.remove();
    if (!ok) throw new Error('The text could not be copied.');
  }
}

const saveFile = (name: string, text: string) => invoke<string | null>('copy_save_file', { name, text });
const saveEach = (folder: string, files: { name: string; text: string }[]) => invoke<string | null>('copy_save_each', { folder, files });

/** The notes as the editor last saved them */
async function notesOf(meeting: Meeting): Promise<string | null> {
  try {
    // Parity: a copy says [image] where the editor names a picture
    return withoutPictures((await getNotes(meeting.id)).markdown);
  } catch {
    return meeting.notes_markdown && withoutPictures(meeting.notes_markdown);
  }
}

async function attempt(work: () => Promise<void>) {
  try {
    await work();
  } catch (e) {
    say(problemText(e));
  }
}

/** Parity: a summary as Markdown, on the clipboard */
export async function copySummary(text: string) {
  try {
    await copyText(text);
    say(copiedNote(wordCount(text), 'Copied the summary'));
  } catch (e) {
    say(problemText(e));
  }
}

/** Notes and transcript with a summary prompt, for any AI chat */
export async function copyForAI(meetingId: string) {
  await attempt(async () => {
    const m = await getMeeting(meetingId);
    if (!m) throw new Error('The meeting could not be read.');
    const { text, words } = forAnotherAI(m, await notesOf(m));
    await copyText(text);
    say(`${copiedNote(words, 'Copied with a summary prompt')} Paste it into any AI chat.`);
  });
}

async function fullMeetings(ids: string[]): Promise<Meeting[]> {
  const all = await Promise.all(ids.map((id) => getMeeting(id)));
  const found = all.filter((m): m is Meeting => m !== null);
  return Promise.all(found.map(async (m) => ({ ...m, notes_markdown: await notesOf(m) })));
}

/** A meeting's More menu: the whole meeting for an AI, copied or saved */
export function meetingItems(meeting: Pick<Meeting, 'id' | 'title' | 'created_at'>): MenuItem[] {
  return [
    {
      key: 'bundle',
      label: 'Copy everything for AI',
      onChoose: () =>
        void attempt(async () => {
          const { text, words } = bundle(await fullMeetings([meeting.id]), null);
          await copyText(text);
          say(copiedNote(words));
        }),
    },
    {
      key: 'save',
      label: 'Save as a Markdown file',
      onChoose: () =>
        void attempt(async () => {
          const { text } = bundle(await fullMeetings([meeting.id]), null);
          const saved = await saveFile(meetingFileName(meeting), text);
          if (saved) say(`Saved as \u201c${saved}\u201d.`);
        }),
    },
  ];
}

/** A folder's menu in the sidebar: every meeting in it, oldest first */
export function folderItems(folder: Folder, meetingIds: string[]): MenuItem[] {
  if (meetingIds.length === 0) return [];
  const all = () => fullMeetings(meetingIds);
  return [
    {
      key: 'bundle',
      label: 'Copy everything for AI',
      onChoose: () =>
        void attempt(async () => {
          const { text, words } = bundle(await all(), folder.name);
          await copyText(text);
          say(copiedNote(words));
        }),
    },
    {
      key: 'one-file',
      label: 'Export as one file',
      onChoose: () =>
        void attempt(async () => {
          const { text } = bundle(await all(), folder.name);
          const saved = await saveFile(`${cleanName(folder.name)}.md`, text);
          if (saved) say(`Saved as \u201c${saved}\u201d.`);
        }),
    },
    {
      key: 'each',
      label: 'Export each meeting as a file',
      onChoose: () =>
        void attempt(async () => {
          const files = (await all()).map((m) => ({ name: meetingFileName(m), text: bundle([m], null).text }));
          const made = await saveEach(folder.name, files);
          if (made) say(`Saved ${files.length} ${files.length === 1 ? 'file' : 'files'} in a new folder, \u201c${made}\u201d.`);
        }),
    },
  ];
}

const CHOICES: { key: keyof CopyOptions; label: string }[] = [
  { key: 'timestamps', label: 'Times' },
  { key: 'speakers', label: 'Speaker names' },
  { key: 'heading', label: 'Title and date' },
  { key: 'paragraphs', label: 'Join into paragraphs' },
];

/** "Copy" on a meeting: the transcript with the person's choices, or notes and transcript for an AI */
export function CopyPanel({ meeting }: { meeting: Meeting }) {
  const [open, setOpen] = useState(false);
  const [options, setOptions] = useState<CopyOptions>(() => readCopyOptions());
  const panel = useRef<HTMLDivElement>(null);
  const opener = useRef<HTMLButtonElement>(null);
  const id = useId();
  useEffect(() => {
    if (!open) return;
    panel.current?.querySelector<HTMLElement>('input')?.focus();
    const away = (e: PointerEvent) => {
      if (!panel.current?.contains(e.target as Node) && !opener.current?.contains(e.target as Node)) setOpen(false);
    };
    window.addEventListener('pointerdown', away);
    return () => window.removeEventListener('pointerdown', away);
  }, [open]);
  const choose = (key: keyof CopyOptions, on: boolean) => {
    const next = { ...options, [key]: on };
    setOptions(next);
    writeCopyOptions(next);
  };
  const close = () => {
    setOpen(false);
    opener.current?.focus();
  };
  return (
    <span className="menu-holder">
      <button ref={opener} type="button" className="quiet-button" aria-expanded={open} aria-controls={id} onClick={() => setOpen((o) => !o)}>
        Copy
      </button>
      {open && (
        <div
          ref={panel}
          id={id}
          className="copy-panel menu menu-right"
          role="dialog"
          aria-label="Copy"
          onKeyDown={(e) => {
            if (e.key === 'Escape') {
              e.preventDefault();
              close();
            }
          }}
        >
          <fieldset>
            <legend>The transcript, with</legend>
            {CHOICES.map((c) => (
              <label key={c.key} className="sys-choice">
                <input type="checkbox" checked={options[c.key]} onChange={(e) => choose(c.key, e.target.checked)} />
                {c.label}
              </label>
            ))}
          </fieldset>
          <p className="copy-example" aria-label="Example line">
            {exampleLine(options)}
          </p>
          <div className="copy-actions">
            <button
              type="button"
              className="quiet-button"
              disabled={meeting.segments.length === 0}
              onClick={() =>
                void attempt(async () => {
                  const text = transcriptText(meeting, options);
                  await copyText(text);
                  close();
                  say(copiedNote(text.split(/\s+/).filter(Boolean).length, 'Transcript copied'));
                })
              }
            >
              Copy transcript
            </button>
            <button
              type="button"
              className="quiet-button"
              onClick={() => {
                close();
                void copyForAI(meeting.id);
              }}
            >
              Copy notes and transcript for another AI
            </button>
          </div>
        </div>
      )}
    </span>
  );
}

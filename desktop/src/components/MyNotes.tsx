'use client';

// My notes (plan AE5b): a plain page to type on, saved by itself a moment after typing stops,
// on a saved meeting and beside the live transcript while recording. Markdown lines become the
// earlier app's blocks in the core. Notes holding a table are shown, not edited. A picture is a
// line of its own in the text (`[image 3f2a9c1b]`) and shown under it (parity).
// "Add to note" from an answer comes here when the editor is open, so nothing typed is lost.

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { inApp, problemText } from '@/lib/api';
import { addAnswer, ADD_TO_NOTE, getNotes, notesFlushed, notesPending, onNotesFlush, saveNotes, SAVE_AFTER_MS, type AddToNote } from '@/lib/notes';
import { parseBlocks } from '@/lib/markdown';
import { addNotePicture, addNotePictureFile, PICTURE_KINDS, refusal, takePictures, withLine, withoutLine } from '@/lib/parity-recording';
import { type Box, boxKey, markLine, pastBox, soundsPromised, tickBox } from '@/lib/typed';
import { Blocks } from './Markdown';
import { Menu } from './Menu';
import { NoteBoxes } from './NoteBoxes';
import { NotePictures } from './NotePictures';
import { markNotesUnsaved } from '@/lib/meetings';

type Props = {
  meetingId: string;
  /** Recorded on another device: shown, never changed */
  locked?: boolean;
  /** What the meeting page already has, shown until the editor has read the notes */
  shown?: string | null;
  /** A smaller page beside the live transcript */
  live?: boolean;
  /** AE6: a new meeting: ready to type at once */
  focus?: boolean;
  /** Parity: the notes as they are now saved, so the summary knows there are some */
  onSaved?: (markdown: string) => void;
  /** Who was there, offered when a line is marked as a promise */
  people?: string[];
};

type Status = 'idle' | 'saving' | 'saved' | 'problem';

/** A file's bytes as base64 */
function base64(file: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).split(',')[1] ?? '');
    reader.onerror = () => reject(new Error('The picture could not be read.'));
    reader.readAsDataURL(file);
  });
}

// Notes whose save failed as their page was left, by meeting: put back when it is opened again
const unsaved = new Map<string, { text: string; base: string }>();
const TRY_AGAIN_MS = 5000;
// How many editors hold typing not saved yet
let holding = 0;

export function MyNotes({ meetingId, locked = false, shown = null, live = false, focus = false, onSaved, people = [] }: Props) {
  const told = useRef(onSaved);
  told.current = onSaved;
  const [text, setText] = useState<string | null>(null);
  const [editable, setEditable] = useState(true);
  const [reason, setReason] = useState<string | null>(null);
  const [status, setStatus] = useState<Status>('idle');
  const [problem, setProblem] = useState<string | null>(null);
  const [unread, setUnread] = useState(false);
  // What the editor's text grew from: the last text it saved (or read). The core keeps lines
  // added since (a bookmark) and never brings back lines removed here.
  const base = useRef<string>('');
  const pending = useRef(false);
  const setPending = useCallback((on: boolean) => {
    if (pending.current === on || !inApp()) return;
    pending.current = on;
    // A page left while it saves and the one opened next can both hold typing
    holding += on ? 1 : -1;
    void notesPending(holding > 0).catch(() => {});
  }, []);
  const latest = useRef<string>('');
  const timer = useRef<number | undefined>(undefined);
  const saving = useRef<Promise<void> | null>(null);
  const flushing = useRef<() => Promise<void>>(async () => {});
  // The page is still open
  const here = useRef(true);
  useEffect(() => {
    here.current = true;
    return () => {
      here.current = false;
    };
  }, []);
  const area = useRef<HTMLTextAreaElement>(null);
  // AE6: once the notes are read, the page takes the typing
  const focused = useRef(false);
  useEffect(() => {
    if (!focus || focused.current || text === null || !editable) return;
    focused.current = true;
    area.current?.focus();
  }, [focus, text, editable]);

  useEffect(() => {
    if (!inApp()) return;
    let gone = false;
    getNotes(meetingId)
      .then((n) => {
        if (gone) return;
        base.current = n.markdown;
        latest.current = n.markdown;
        setText(n.markdown);
        setEditable(n.editable && !locked);
        setReason(n.reason);
        const kept = unsaved.get(meetingId);
        if (kept && n.editable && !locked) {
          unsaved.delete(meetingId);
          base.current = kept.base;
          latest.current = kept.text;
          setText(kept.text);
          void flushing.current();
        }
      })
      .catch((e) => {
        if (gone) return;
        setUnread(true);
        setProblem(`The notes could not be opened for editing: ${problemText(e)}`);
      });
    return () => {
      gone = true;
    };
  }, [meetingId, locked]);

  const save = useCallback(async () => {
    window.clearTimeout(timer.current);
    timer.current = undefined;
    const sent = latest.current;
    if (sent === base.current) return;
    setStatus('saving');
    try {
      const n = await saveNotes(meetingId, sent, base.current);
      // Lines added meanwhile come back; shown only if nothing was typed since. Otherwise the
      // text typed since grew from what was sent, and the next save merges again from there.
      if (latest.current === sent) {
        base.current = n.markdown;
        if (n.markdown !== sent) {
          latest.current = n.markdown;
          setText(n.markdown);
        }
      } else {
        base.current = sent;
      }
      setPending(latest.current !== base.current);
      markNotesUnsaved(meetingId, latest.current !== base.current);
      told.current?.(n.markdown);
      setStatus('saved');
      setProblem(null);
    } catch (e) {
      if (!here.current) {
        unsaved.set(meetingId, { text: sent, base: base.current });
        return;
      }
      setStatus('problem');
      setProblem(problemText(e));
      // Tried again by itself, unless typing has already set the next save going
      timer.current ??= window.setTimeout(() => void flushing.current(), TRY_AGAIN_MS);
    }
  }, [meetingId]);

  const flush = useCallback(async () => {
    // One at a time, also when two wait for the same save
    while (saving.current) await saving.current;
    const p = save();
    saving.current = p;
    await p;
    saving.current = null;
  }, [save]);
  flushing.current = flush;

  // Asked by the core before the app quits or the window closes
  useEffect(() => {
    if (!inApp()) return;
    const stop = onNotesFlush(() => {
      void flush()
        .catch(() => {})
        .finally(() => void notesFlushed().catch(() => {}));
    });
    return () => {
      void stop.then((f) => f());
    };
  }, [flush]);

  // Saved when leaving the page too, after a save already on its way: that one says what this
  // text grew from. A quit waits for both.
  useEffect(
    () => () => {
      void flush().finally(() => setPending(false));
    },
    [flush, setPending],
  );

  // An answer from Ask goes in after what is typed, saved at once
  useEffect(() => {
    const take = (e: Event) => {
      const d = (e as CustomEvent<AddToNote>).detail;
      if (d.meetingId !== meetingId || !editable || text === null) return;
      e.preventDefault();
      d.done = (async () => {
        await flush();
        if (latest.current !== base.current) throw new Error('Your notes are not saved yet, so the answer was not added. Try again in a moment.');
        const before = latest.current;
        const n = await addAnswer(meetingId, d.question, d.answer);
        told.current?.(n.markdown);
        // Typed since: that stays, and its save brings the answer in after it
        if (latest.current !== before) return;
        base.current = n.markdown;
        latest.current = n.markdown;
        setText(n.markdown);
        setStatus('saved');
      })();
    };
    window.addEventListener(ADD_TO_NOTE, take);
    return () => window.removeEventListener(ADD_TO_NOTE, take);
  }, [meetingId, editable, text, flush]);

  const change = useCallback(
    (v: string) => {
      latest.current = v;
      setText(v);
      setPending(true);
      // AE6: kept from the empty-meeting tidy-up until this text is saved
      markNotesUnsaved(meetingId, true);
      setStatus('idle');
      window.clearTimeout(timer.current);
      timer.current = window.setTimeout(() => void flush(), SAVE_AFTER_MS);
    },
    [meetingId, flush, setPending],
  );

  // Put in as if typed, so Undo takes it back; only the part that differs is replaced
  const write = (next: string, from: number, to = from) => {
    const el = area.current;
    const was = latest.current;
    if (el && next !== was) {
      let a = 0;
      while (a < was.length && was[a] === next[a]) a += 1;
      let b = 0;
      while (b < was.length - a && b < next.length - a && was[was.length - 1 - b] === next[next.length - 1 - b]) b += 1;
      el.focus();
      el.setSelectionRange(a, was.length - b);
      const put = next.slice(a, next.length - b);
      document.execCommand(put ? 'insertText' : 'delete', false, put);
    }
    if (latest.current !== next) change(next);
    const place = () => {
      el?.focus();
      el?.setSelectionRange(from, to);
    };
    // At once, so the next key lands there; after the page has the text when it was not typed in
    if (el?.value === next) place();
    else window.requestAnimationFrame(place);
  };

  // A box is ticked in the text, so Undo takes it back; the keyboard stays where it was
  const caret = useRef<number | null>(null);
  const tick = (box: Box) => {
    const el = area.current;
    const had = document.activeElement;
    const next = tickBox(latest.current, box);
    const grew = next.length - latest.current.length;
    const moved = (at: number) => (at >= box.words ? at + grew : at);
    write(next, moved(el?.selectionStart ?? 0), moved(el?.selectionEnd ?? 0));
    if (had !== el && had instanceof HTMLElement) had.focus({ preventScroll: true });
  };
  const ticking = useRef(tick);
  ticking.current = tick;
  const onTick = useCallback((box: Box) => ticking.current(box), []);

  // The line the cursor is on becomes a promise or a decision, its words kept
  const markAs = (who: string | null) => {
    const el = area.current;
    const put = markLine(latest.current, el ? el.selectionStart : latest.current.length, who, people);
    write(put.text, put.at);
  };
  // Someone who was not there: their name is typed over the word that stands for it
  const markOther = () => {
    const el = area.current;
    const put = markLine(latest.current, el ? el.selectionStart : latest.current.length, 'Name', people);
    const at = put.text.indexOf('] Name:', put.text.lastIndexOf('\n', put.at - 1) + 1) + 2;
    if (at > 1) write(put.text, at, at + 4);
  };
  // A line that reads like a promise, offered to be marked as one
  const [typing, setTyping] = useState<number | null>(null);
  const [no, setNo] = useState<Set<string>>(new Set());
  const sounds = useMemo(() => (text === null || !editable ? null : soundsPromised(text, people, typing, no)), [text, editable, people, typing, no]);

  // Parity: pictures, one after another, each on a line of its own where the cursor is
  const picker = useRef<HTMLInputElement>(null);
  const addPictures = useCallback(
    async (adds: (() => Promise<string>)[]) => {
      setProblem(null);
      for (const add of adds) {
        try {
          const line = await add();
          // The page was left meanwhile: its text is saved, so nothing is put in it now
          if (!here.current) return;
          const el = area.current;
          const put = withLine(latest.current, el ? el.selectionStart : latest.current.length, line);
          change(put.text);
          window.requestAnimationFrame(() => el?.setSelectionRange(put.at, put.at));
          await new Promise((next) => window.requestAnimationFrame(next));
        } catch (e) {
          setProblem(problemText(e));
        }
      }
    },
    [change],
  );
  const addFiles = useCallback(
    (files: File[]) =>
      addPictures(
        files.map((f) => async () => {
          const why = refusal(f);
          if (why) throw new Error(why);
          return addNotePicture(meetingId, await base64(f));
        }),
      ),
    [addPictures, meetingId],
  );
  const editing = text !== null && editable;
  useEffect(() => {
    if (!editing) return;
    return takePictures((paths) => void addPictures(paths.map((p) => () => addNotePictureFile(meetingId, p))));
  }, [editing, addPictures, meetingId]);

  // The page grows with what is typed
  useEffect(() => {
    const el = area.current;
    if (!el) return;
    el.style.height = 'auto';
    el.style.height = `${Math.max(live ? 160 : 120, el.scrollHeight)}px`;
  }, [text, live]);

  const readOnly = useMemo(() => parseBlocks(text ?? shown ?? ''), [text, shown]);

  return (
    <div className={`my-notes${live ? ' live' : ''}`} data-my-notes>
      {text === null || !editable ? (
        <>
          {(text ?? shown) ? <Blocks blocks={readOnly} /> : <p className="empty">{text === null && !locked && !unread ? '\u00a0' : 'No notes.'}</p>}
          {reason && <p className="notes-hint">{reason}</p>}
          {locked && <p className="notes-hint">Recorded on another device; its notes are changed there.</p>}
        </>
      ) : (
        <div className="notes-paper">
          <textarea
            ref={area}
            className="notes-page"
            aria-label="My notes"
            placeholder="Write your notes..."
            value={text}
            spellCheck
            onChange={(e) => change(e.target.value)}
            onSelect={(e) => {
              const el = e.currentTarget;
              const to = el.selectionStart === el.selectionEnd ? pastBox(el.value, el.selectionStart, caret.current) : null;
              if (to !== null) el.setSelectionRange(to, to);
              caret.current = el.selectionStart === el.selectionEnd ? el.selectionStart : null;
              setTyping(el.selectionStart);
            }}
            onKeyDown={(e) => {
              const el = e.currentTarget;
              if (e.nativeEvent.isComposing || el.selectionStart !== el.selectionEnd) return;
              const put = boxKey(el.value, el.selectionStart, e.key);
              if (!put) return;
              e.preventDefault();
              write(put.text, put.at);
            }}
            onPaste={(e) => {
              // Copied text wins over the picture of it some apps put beside it
              const files = [...e.clipboardData.files];
              if (!files.length || e.clipboardData.getData('text/plain')) return;
              e.preventDefault();
              void addFiles(files);
            }}
            onBlur={() => {
              setTyping(null);
              if (latest.current !== base.current) void flush();
            }}
          />
          <NoteBoxes text={text} onTick={onTick} />
        </div>
      )}
      <NotePictures meetingId={meetingId} text={text ?? shown ?? ''} onRemove={editing ? (line) => change(withoutLine(latest.current, line)) : undefined} />
      {editing && sounds && (
        <p className="notes-sounds">
          <span>
            {'\u201c'}
            {sounds.line.trim()}
            {'\u201d'} sounds like a promise.
          </span>
          <button
            type="button"
            className="text-link"
            onClick={() => {
              const line = `- [ ] ${sounds.who}: ${sounds.words}`;
              write(latest.current.slice(0, sounds.from) + line + latest.current.slice(sounds.to), sounds.from + line.length);
            }}
          >
            Keep it as one
          </button>
          <button type="button" className="quiet-button" onClick={() => setNo((n) => new Set(n).add(sounds.line))}>
            No
          </button>
        </p>
      )}
      {editing && (
        <div className="notes-add">
          <Menu
            label="Mark this line as a promise"
            className="text-link"
            button="Promise"
            items={[
              { key: 'me', label: 'I will', onChoose: () => markAs('me') },
              ...people.map((name) => ({ key: `person-${name}`, label: `${name} will`, onChoose: () => markAs(name) })),
              { key: 'other', label: 'Someone else will', onChoose: markOther },
            ]}
          />
          <button type="button" className="text-link" title="Mark this line as a decision" onClick={() => markAs(null)}>
            Decision
          </button>
          <button type="button" className="text-link" onClick={() => picker.current?.click()}>
            Add a picture
          </button>
          <input
            ref={picker}
            type="file"
            hidden
            multiple
            accept={PICTURE_KINDS.join(',')}
            aria-label="Pictures for the notes"
            onChange={(e) => {
              const files = [...(e.target.files ?? [])];
              e.target.value = '';
              void addFiles(files);
            }}
          />
        </div>
      )}
      <p className="notes-status" role="status" aria-live="polite">
        {status === 'saving' ? 'Saving\u2026' : status === 'saved' ? 'Saved' : '\u00a0'}
      </p>
      {problem && (
        <p className="summary-problem" role="alert">
          {problem}
        </p>
      )}
    </div>
  );
}

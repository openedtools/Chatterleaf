'use client';

// A saved meeting: its title and a small line of facts, who spoke when, the summary on a torn
// cream sheet, my notes on a peach slip, and the transcript beside them as a quiet document.
// The reading view folds the sidebar away and puts everything in one centred column.

import { useEffect, useMemo, useRef, useState } from 'react';
import { leafColour, useLibrary } from './Library';
import { Menu } from './Menu';
import { useSummaryWriter, type Writer } from './SummaryWriter';
import { AskBox } from './AskBox';
import { BookmarkIcon } from './BookmarkMarks';
import { bookmarkTimes } from '@/lib/bookmarks';
import { MyNotes } from './MyNotes';
import { WhoWasThere } from './WhoWasThere';
import { RenameField } from './MeetingActions';
import { firstWords, toNotes } from '@/lib/typed';
import { MeetingMore } from './MeetingMore';
import { CopyPanel, meetingItems } from './Handoff';
import { isSlot, Transcript } from './Transcript';
import { SpeakerTools } from './SpeakerTools';
import { useSpeakersDetected } from '@/lib/whoSpoke';
import { getMeeting, listPeople, nameSpeaker, problemText } from '@/lib/api';
import { Blocks, type OnTime } from './Markdown';
import { CalendarIcon, ClockIcon, ColumnsIcon, FolderIcon, ReadIcon } from './Icons';
import { LeafMark, Torn } from './Paper';
import { clock, dayDate, length, lineAt, speakerColour, speakerLabel, stretches } from '@/lib/format';
import { parseBlocks, sectionKind, sections, type Section } from '@/lib/markdown';
import type { DecisionTime, Meeting, Person, Segment } from '@/lib/types';
import { RecordedOn } from './RecordedOn';
// AE6: the split, the audio in words, a notes-first meeting, a summary changed by hand, pages
import { AudioStatus, NoRecording, SplitBar, SummaryEdit, useSplit } from './MeetingParts';
import { summaryDraft } from '@/lib/summaryDrafts';
import { meetingLines, showMeetingFolder } from '@/lib/api';
import { keepFlag, readFlag, TRANSCRIPT_HIDDEN_KEY } from '@/lib/meetings';
import type { AudioView, LineCursor, Part } from '@/lib/types';
import { say } from './Handoff';
// Parity: paste, language and model on the sheet, and the lines that come from the notes
import { copySummary } from './Handoff';
import { LanguagePanel, languageNow, ModelPanel, PasteSummary, ReplaceAsk, useSummaryLanguage } from './SummaryTools';
import { languageName } from '@/lib/languages';
import type { Inline } from '@/lib/markdown';
import { noteMatcher, plainWords } from '@/lib/noteLines';
import { defaultLanguage } from '@/lib/summaryLanguage';

/** How many lines each later page of a long transcript brings */
const PAGE = 1000;

const speakerFill = (n: number, share = 0.5) => `color-mix(in srgb, rgb(var(--speaker-${n})) ${Math.round(share * 100)}%, rgb(var(--paper)))`;

const working = (w: Writer) => w.phase === 'starting' || w.phase === 'reading' || w.phase === 'writing';

/** Write summary or Write again, the template, Stop while it writes, and why it failed */
function SummaryControls({ writer, has, elsewhere, notes, onlyNotes, onWrite }: { writer: Writer; has: boolean; elsewhere: boolean; notes: boolean; onlyNotes: boolean; onWrite: () => void }) {
  if (elsewhere) return <p className="summary-note">Recorded on another device; its summary is written there.</p>;
  const label = onlyNotes ? (has ? 'Tidy my notes again' : 'Tidy my notes') : `${has ? 'Write again' : 'Write summary'}${notes ? ' (uses your notes)' : ''}`;
  return (
    <div className="summary-controls">
      {working(writer) ? (
        <>
          <span className="summary-step" role="status">
            {writer.step ?? (writer.phase === 'writing' ? 'Writing' : 'Starting')}
          </span>
          <button type="button" className="quiet-button" onClick={writer.stop}>
            Stop
          </button>
        </>
      ) : (
        <>
          {writer.templates.length > 0 && (
            <label className="template-pick">
              <span className="visually-hidden">Template</span>
              <select value={writer.template} onChange={(e) => writer.setTemplate(e.target.value)} aria-label="Template">
                {writer.templates.map((t) => (
                  <option key={t.id} value={t.id} title={t.description}>
                    {t.name}
                  </option>
                ))}
              </select>
            </label>
          )}
          <button type="button" className="paper-button" onClick={onWrite}>
            {label}
          </button>
        </>
      )}
    </div>
  );
}

function Summary({
  meetingId,
  text,
  writer,
  elsewhere,
  notes,
  onlyNotes = false,
  onTime,
  onEdit,
}: {
  meetingId: string;
  text: string | null;
  writer: Writer;
  elsewhere: boolean;
  /** The person's own notes as they are saved now */
  notes: string | null;
  /** A meeting with notes and no recording: the summary tidies the notes */
  onlyNotes?: boolean;
  onTime?: OnTime;
  onEdit?: () => void;
}) {
  // Parity: what is open on the sheet beside the summary itself
  const [panel, setPanel] = useState<'paste' | 'language' | 'model' | 'replace' | null>(null);
  const language = useSummaryLanguage(meetingId);
  const busy = working(writer);
  const write = () => {
    if (writer.pasted && writer.text) return setPanel('replace');
    setPanel(null);
    writer.write();
  };
  const hasNotes = !!notes?.trim();
  // Which lines come from the notes; a summary the person pasted is all theirs, so none is marked
  const fromNotes = useMemo(() => {
    const matches = writer.pasted ? null : noteMatcher(notes);
    return matches ? (line: Inline[]) => matches(plainWords(line)) : undefined;
  }, [notes, writer.pasted]);
  const parts = useMemo(() => (text ? sections(parseBlocks(text)) : []), [text]);
  // The softer drawing needs at least one line that is the person's, or it only looks faded
  const marks = useMemo(() => {
    if (!fromNotes) return undefined;
    const lines = parts.flatMap((p) => p.blocks).flatMap((b) => (b.kind === 'list' ? b.items.map((i) => i.children) : b.kind === 'paragraph' ? [b.children] : []));
    return lines.some(fromNotes) && !lines.every(fromNotes) ? fromNotes : undefined;
  }, [parts, fromNotes]);
  const intro = parts.filter((p) => p.title === null);
  const titled = parts.filter((p) => p.title !== null);
  const decisions = titled.find((p) => sectionKind(p.title) === 'decisions');
  const actions = titled.find((p) => sectionKind(p.title) === 'actions');
  // Decisions and action items side by side when there is room; the rest in order below
  const pair = decisions && actions ? [decisions, actions] : [];
  const rest = titled.filter((p) => !pair.includes(p));
  const part = (p: Section) => (
    <div key={`${parts.indexOf(p)}-${p.title}`}>
      <h3 className="part-title">{p.title}</h3>
      <Blocks blocks={p.blocks} onTime={onTime} fromNotes={marks} style={sectionKind(p.title) === 'decisions' ? 'dots' : sectionKind(p.title) === 'actions' ? 'tasks' : 'plain'} />
    </div>
  );
  const two = language.view?.found === 'two' && !language.chosen && !defaultLanguage() ? language.view : null;
  return (
    <Torn tone="sheet" seed={2} label="Summary">
      <div className="summary-head">
        <h2 className="section-title">Summary</h2>
        <SummaryControls writer={writer} has={!!writer.text} elsewhere={elsewhere} notes={hasNotes} onlyNotes={onlyNotes} onWrite={write} />
        {onEdit && text && !elsewhere && !busy && (
          <button type="button" className="quiet-button" onClick={onEdit}>
            Edit
          </button>
        )}
        {(!elsewhere || text) && (
          <Menu
            label="Summary options"
            button="Options"
            align="right"
            items={[
              ...(text && !busy ? [{ key: 'copy', label: 'Copy summary', onChoose: () => void copySummary(text) }] : []),
              ...(elsewhere
                ? []
                : [
                    { key: 'paste', label: 'Paste my own summary', onChoose: () => setPanel('paste') },
                    { key: 'language', label: `Language: ${languageNow(language)}`, onChoose: () => setPanel('language') },
                    { key: 'model', label: 'Change the model', onChoose: () => setPanel('model') },
                  ]),
            ]}
          />
        )}
      </div>
      {panel === 'replace' && (
        <ReplaceAsk
          onNo={() => setPanel(null)}
          onYes={() => {
            setPanel(null);
            writer.write();
          }}
        />
      )}
      {panel === 'language' && <LanguagePanel language={language} onDone={() => setPanel(null)} />}
      {panel === 'model' && <ModelPanel onDone={() => setPanel(null)} />}
      {panel === 'paste' && (
        <PasteSummary
          meetingId={meetingId}
          replaces={!!writer.text}
          onCancel={() => setPanel(null)}
          onSaved={(md) => {
            writer.paste(md);
            setPanel(null);
            say('Your summary is saved.');
          }}
        />
      )}
      {writer.phase === 'failed' && writer.problem && (
        <>
          <p className="summary-problem" role="alert">
            {writer.problem}
          </p>
          {!elsewhere && panel !== 'model' && (
            <button type="button" className="text-link" onClick={() => setPanel('model')}>
              Change the model
            </button>
          )}
        </>
      )}
      {two && !elsewhere && !busy && !onlyNotes && panel !== 'language' && (
        <p className="summary-note">
          {languageName(two.code)} and {languageName(two.other)} are both spoken here, so the model picks the language.{' '}
          <button type="button" className="text-link" onClick={() => setPanel('language')}>
            Choose one
          </button>
        </p>
      )}
      {!text && writer.phase !== 'writing' && panel !== 'paste' && (
        <p className="empty">
          No summary yet.{' '}
          {!elsewhere && !busy && (
            <button type="button" className="text-link" onClick={() => setPanel('paste')}>
              Paste my own summary
            </button>
          )}
        </p>
      )}
      {marks && !busy && <p className="summary-note notes-key">The stronger lines come from your notes.</p>}
      {intro.map((p, i) => (
        <Blocks key={i} blocks={p.blocks} onTime={onTime} fromNotes={marks} />
      ))}
      {pair.length > 0 && <div className="summary-parts pair">{pair.map(part)}</div>}
      {rest.length > 0 && <div className="summary-parts">{rest.map(part)}</div>}
    </Torn>
  );
}

// AE5b: notes are edited here (MyNotes)
function Notes({ meeting, focus = false, onSaved, people }: { meeting: Meeting; focus?: boolean; onSaved: (markdown: string) => void; people: string[] }) {
  return (
    <Torn tone="slip" seed={5} label="My notes">
      <h2 className="section-title">My notes</h2>
      <MyNotes meetingId={meeting.id} locked={meeting.elsewhere} shown={meeting.notes_markdown} focus={focus} onSaved={onSaved} people={people} />
    </Torn>
  );
}

/** Naming a speaker: type a name or pick someone already known; every line they spoke follows */
function SpeakerNamer({
  meetingId,
  speakerKey,
  current,
  label,
  others = [],
  onDone,
  onChanged,
}: {
  meetingId: string;
  speakerKey: string;
  current: string | null;
  label: string;
  /** AE5b: the meeting's other speakers, to merge with */
  others?: [string, string][];
  /** The new name (null when cleared), or undefined when nothing changed */
  onDone: (name: string | null | undefined) => void;
  /** AE5b: speakers merged or taken away */
  onChanged?: () => void;
}) {
  const [name, setName] = useState(current ?? '');
  const [people, setPeople] = useState<Person[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    listPeople()
      .then(setPeople)
      .catch(() => setPeople([]));
  }, []);
  const save = async (value: string | null) => {
    try {
      onDone(await nameSpeaker(meetingId, speakerKey, value));
    } catch (e) {
      setProblem(String(e));
    }
  };
  return (
    <form
      className="speaker-namer"
      aria-label={`Name ${label}`}
      onSubmit={(e) => {
        e.preventDefault();
        if (name.trim()) void save(name.trim());
      }}
    >
      <label htmlFor="speaker-name">Who is {label}?</label>
      <input id="speaker-name" list="people-names" value={name} autoFocus autoComplete="off" onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === 'Escape' && onDone(undefined)} />
      <datalist id="people-names">
        {people.map((p) => (
          <option key={p.id} value={p.name} />
        ))}
      </datalist>
      <button type="submit" className="paper-button" disabled={!name.trim()}>
        Save
      </button>
      {current && (
        <button type="button" className="quiet-button" onClick={() => void save(null)}>
          Clear name
        </button>
      )}
      <button type="button" className="quiet-button" onClick={() => onDone(undefined)}>
        Cancel
      </button>
      {problem && (
        <span className="summary-problem" role="alert">
          {problem}
        </span>
      )}
      {onChanged && <SpeakerTools meetingId={meetingId} speakerKey={speakerKey} name={label} others={others} named={Boolean(current)} onName={(n) => void save(n)} onChanged={onChanged} />}
    </form>
  );
}

/** Who spoke when, across the whole meeting; a click goes to that moment in the transcript */
function Timeline({
  meeting,
  notes,
  decisions,
  onPick,
  onNamed,
  onChanged,
}: {
  meeting: Meeting;
  /** They hold the bookmarks */
  notes: string | null;
  decisions: DecisionTime[];
  onPick: (s: Segment) => void;
  onNamed: (key: string, name: string | null) => void;
  /** AE5b: speakers merged or taken away */
  onChanged: () => void;
}) {
  const [open, setOpen] = useState(true);
  const [naming, setNaming] = useState<string | null>(null);
  const total = meeting.length_s;
  const parts = useMemo(() => stretches(meeting.segments, total), [meeting.segments, total]);
  const bookmarks = useMemo(() => bookmarkTimes(notes).filter((t) => t <= (total ?? 0)), [notes, total]);
  // Each speaker once, by their slot, with how they are called now
  const legend = useMemo(() => {
    const seen = new Map<string, { label: string; colour: number }>();
    for (const s of meeting.segments) {
      const label = speakerLabel(s);
      if (s.speaker_key && label && !seen.has(s.speaker_key)) seen.set(s.speaker_key, { label, colour: speakerColour(s.speaker_key) });
    }
    return [...seen];
  }, [meeting.segments]);
  if (!total || parts.length === 0) return null;
  return (
    <section className="timeline" aria-label="Who spoke when">
      <div className="timeline-head">
        <strong>Who spoke when</strong>
        <button type="button" className="quiet-button" aria-expanded={open} onClick={() => setOpen(!open)}>
          {open ? 'Hide' : 'Show'}
        </button>
        {open && (
          <span className="legend">
            {legend.map(([key, { label, colour }]) =>
              meeting.elsewhere || !isSlot(key) ? (
                <span key={key}>
                  <i style={{ background: speakerFill(colour) }} />
                  {label}
                </span>
              ) : (
                <button key={key} type="button" className="legend-name" aria-label={`Name ${label}`} aria-expanded={naming === key} onClick={() => setNaming(naming === key ? null : key)}>
                  <i style={{ background: speakerFill(colour) }} />
                  {label}
                </button>
              ),
            )}
          </span>
        )}
      </div>
      {open && naming && (
        <SpeakerNamer
          key={naming}
          meetingId={meeting.id}
          speakerKey={naming}
          current={meeting.segments.find((s) => s.speaker_key === naming)?.speaker_name ?? null}
          label={legend.find(([k]) => k === naming)?.[1].label ?? naming}
          others={legend.filter(([k]) => k !== naming && isSlot(k)).map(([k, v]) => [k, v.label])}
          onDone={(name) => {
            if (name !== undefined) onNamed(naming, name);
            setNaming(null);
          }}
          onChanged={() => {
            setNaming(null);
            onChanged();
          }}
        />
      )}
      {open && (
        <>
          {(decisions.length > 0 || bookmarks.length > 0) && (
            <div className="decision-marks" aria-label={bookmarks.length === 0 ? 'Decisions' : decisions.length === 0 ? 'Bookmarks' : 'Decisions and bookmarks'}>
              {bookmarks.map((at) => (
                <button
                  key={`bookmark-${at}`}
                  type="button"
                  className="decision-mark"
                  style={{ left: `${(at / total) * 100}%` }}
                  title={`Bookmark (${clock(at)})`}
                  aria-label={`Bookmark at ${clock(at)}`}
                  onClick={() => {
                    const line = lineAt(meeting.segments, total, at / total);
                    if (line) onPick(line);
                  }}
                >
                  <BookmarkIcon size={14} />
                </button>
              ))}
              {decisions
                .filter((d) => d.at <= total)
                .map((d, i) => (
                  <button
                    key={`${d.at}-${i}`}
                    type="button"
                    className="decision-mark"
                    style={{ left: `${(d.at / total) * 100}%` }}
                    title={`${d.text} (${clock(d.at)})`}
                    aria-label={`Decision at ${clock(d.at)}: ${d.text}`}
                    onClick={() => {
                      const line = lineAt(meeting.segments, total, d.at / total);
                      if (line) onPick(line);
                    }}
                  >
                    <LeafMark size={14} colour="rgb(var(--sage-leaf))" vein={false} />
                  </button>
                ))}
            </div>
          )}
          <button
            type="button"
            className="band"
            aria-label="Go to a moment in the transcript"
            onClick={(e) => {
              const box = e.currentTarget.getBoundingClientRect();
              const line = lineAt(meeting.segments, total, (e.clientX - box.left) / box.width);
              if (line) onPick(line);
            }}
          >
            {parts.map((p) => (
              <span key={p.id} title={p.label ?? undefined} style={{ left: `${p.from * 100}%`, width: `${Math.max(p.to - p.from, 0.003) * 100}%`, background: speakerFill(p.colour) }} />
            ))}
          </button>
          <div className="ticks" aria-hidden="true">
            {[0, 0.25, 0.5, 0.75, 1].map((f) => (
              <span key={f}>{clock(total * f)}</span>
            ))}
          </div>
        </>
      )}
    </section>
  );
}

type PageInfo = {
  /** Every line the meeting has; the rest after the first page come in pages */
  totalLines?: number;
  parts?: Part[];
  audio?: AudioView | null;
  /** Just made by New meeting: My notes is ready to type */
  fresh?: boolean;
  /** Where the next page of lines starts (null: every line is here) */
  next?: LineCursor | null;
};

export function MeetingView({ meeting: loaded, at, totalLines, parts = [], audio: firstAudio = null, fresh = false, next: firstNext = null }: { meeting: Meeting; at?: number | null } & PageInfo) {
  const { reading, setReading, renameMeeting, openMeeting, listing, fileMeeting } = useLibrary();
  // The folder as the list knows it, so a drag in the sidebar shows here at once
  const row = listing?.meetings.find((m) => m.id === loaded.id);
  const folder = row ? (listing?.folders.find((f) => f.id === row.folder_id) ?? null) : loaded.folder;
  const [moveProblem, setMoveProblem] = useState<string | null>(null);
  // The lines change as they are edited and their speakers named
  const [segments, setSegments] = useState(loaded.segments);
  // AE6: the rest of a long transcript, a page at a time, each after the last line read (so
  // lines merged or restored meanwhile never shift what comes next); this view is made again
  // (by its key) for another meeting, so a page never lands in the wrong one
  const [next, setNext] = useState<LineCursor | null>(firstNext);
  const [read, setRead] = useState(loaded.segments.length);
  const total = Math.max(totalLines ?? loaded.segments.length, read);
  useEffect(() => {
    if (!next) return;
    let live = true;
    meetingLines(loaded.id, next, PAGE)
      .then((page) => {
        if (!live) return;
        setSegments((all) => {
          const seen = new Set(all.map((l) => l.id));
          return [...all, ...page.lines.filter((l) => !seen.has(l.id))];
        });
        setRead((n) => n + page.lines.length);
        setNext(page.next);
      })
      .catch((e) => {
        if (!live) return;
        setNext(null);
        setPageProblem(`Only part of the transcript could be read: ${problemText(e)}. Open the meeting again to read the rest.`);
      });
    return () => {
      live = false;
    };
  }, [loaded.id, next]);
  const loading = next ? Math.max(0, total - read) : 0;
  const [pageProblem, setPageProblem] = useState<string | null>(null);
  const [audio, setAudio] = useState<AudioView | null>(firstAudio);
  const [notes, setNotes] = useState(loaded.notes_markdown);
  const notesSaved = (md: string) => {
    setNotes(md);
    openMeeting(loaded.id, firstWords(md));
  };
  const [hidden, setHidden] = useState(false);
  useEffect(() => setHidden(readFlag(TRANSCRIPT_HIDDEN_KEY)), []);
  const split = useSplit();
  const columns = useRef<HTMLDivElement>(null);
  // A meeting with notes only: no folder, no lines
  const notesOnly = audio ? !audio.has_folder && total === 0 : false;
  const [lit, setLit] = useState<string | null>(null);
  // As the list knows it, so a rename in the sidebar shows here, and in copies, at once
  const [named, setTitle] = useState(loaded.title);
  const title = row?.title ?? named;
  const meeting = useMemo(() => ({ ...loaded, title, segments }), [loaded, title, segments]);
  const writer = useSummaryWriter(meeting, (t) => {
    setTitle(t);
    renameMeeting(meeting.id, t);
  });
  const [naming, setNaming] = useState(false);
  const [people, setPeople] = useState<string[]>([]);
  const [editingSummary, setEditingSummary] = useState(() => summaryDraft(loaded.id, writer.text) !== null);
  const timer = useRef<number | undefined>(undefined);
  const facts = [dayDate(meeting.created_at), length(meeting.length_s)];

  const pick = (s: Segment) => {
    document.getElementById(`line-${s.id}`)?.scrollIntoView({ block: 'center', behavior: 'smooth' });
    setLit(s.id);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setLit(null), 1800);
  };
  // A time in the summary or an answer: the line spoken then (the last one started by that moment)
  const goToTime = (seconds: number) => {
    const line = lineAt(meeting.segments, 1, Math.max(0, seconds));
    if (line) pick(line);
  };
  const goTo = meeting.segments.length ? { go: (seconds: number | null) => seconds != null && goToTime(seconds) } : undefined;
  // Opened at a moment (a search hit, a person's line, an answer's source): once the pages reach
  // that moment. The last moment gone to is kept, so a later link into this same meeting goes too.
  const went = useRef<number | null>(null);
  useEffect(() => {
    if (at == null || went.current === at) return;
    const last = segments[segments.length - 1]?.start ?? 0;
    if (next && last < at) return;
    went.current = at;
    window.setTimeout(() => goToTime(at), 50);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [at, segments, next]);
  // AE6 package 5: speakers detected (from More, or after a recording) are read again
  useSpeakersDetected(meeting.id, () => void getMeeting(meeting.id).then((fresh) => fresh && setSegments(fresh.segments)));

  const summarySheet = editingSummary && writer.text ? (
              <Torn tone="sheet" seed={2} label="Summary">
                <h2 className="section-title">Summary</h2>
                <SummaryEdit
                  meetingId={meeting.id}
                  text={writer.text}
                  onCancel={() => setEditingSummary(false)}
                  onSaved={(md) => {
                    writer.replace(md);
                    setEditingSummary(false);
                    say('Summary saved.');
                  }}
                />
              </Torn>
            ) : (
              <Summary meetingId={meeting.id} text={writer.text} writer={writer} elsewhere={meeting.elsewhere} notes={notes} onlyNotes={notesOnly} onTime={goTo} onEdit={() => setEditingSummary(true)} />
            );

  return (
    <article className="meeting" data-reading={reading}>
      <header className="meeting-head">
        {naming && row ? (
          <RenameField row={row} onDone={(said, left) => {
              setNaming(false);
              if (said) say(said);
              if (!left) toNotes();
            }} />
        ) : (
          <h1 tabIndex={-1}>
            {meeting.elsewhere || !row ? (
              title
            ) : (
              <button type="button" className="title-button" title="Change the name" onClick={() => setNaming(true)}>
                {title}
              </button>
            )}
          </h1>
        )}
        <div className="meta">
          {facts[0] && (
            <span>
              <CalendarIcon />
              {facts[0]}
            </span>
          )}
          {facts[1] && (
            <span>
              <ClockIcon />
              {facts[1]}
            </span>
          )}
          <span>
            <FolderIcon />
            <Menu
              label="Move to folder"
              className="quiet-button folder-chip"
              button={
                <>
                  {folder ? folder.name : 'No folder'}
                  {folder && <LeafMark size={14} colour={leafColour(folder.leaf)} vein={false} />}
                </>
              }
              items={[
                ...(listing?.folders ?? []).map((f) => ({
                  key: f.id,
                  label: f.name,
                  icon: <LeafMark size={14} colour={leafColour(f.leaf)} vein={false} />,
                  current: folder?.id === f.id,
                  onChoose: () => {
                    setMoveProblem(null);
                    fileMeeting(meeting.id, f.id).catch((e) => setMoveProblem(problemText(e)));
                  },
                })),
                {
                  key: 'none',
                  label: 'No folder',
                  current: !folder,
                  onChoose: () => {
                    setMoveProblem(null);
                    fileMeeting(meeting.id, null).catch((e) => setMoveProblem(problemText(e)));
                  },
                },
              ]}
            />
            {moveProblem && (
              <span className="side-problem" role="alert">
                {moveProblem}
              </span>
            )}
          </span>
          {meeting.kind === 'thoughts' && <span>My thoughts</span>}
          <RecordedOn meetingId={meeting.id} elsewhere={meeting.elsewhere} />
          <AudioStatus meetingId={meeting.id} audio={audio} onAudio={setAudio} />
          <span style={{ marginLeft: 'auto', display: 'inline-flex', gap: 16 }}>
            <CopyPanel meeting={meeting} />
            <MeetingMore
              meeting={meeting}
              extra={[
                ...meetingItems(meeting),
                ...(audio?.has_folder
                  ? [
                      {
                        key: 'folder',
                        label: 'Open recording folder',
                        onChoose: () => void showMeetingFolder(meeting.id).catch((e) => say(problemText(e))),
                      },
                    ]
                  : []),
              ]}
            />
          </span>
          {!notesOnly && !reading && (
            <button
              type="button"
              className="quiet-button"
              aria-pressed={hidden}
              onClick={() => {
                setHidden(!hidden);
                keepFlag(TRANSCRIPT_HIDDEN_KEY, !hidden);
              }}
            >
              {hidden ? 'Show transcript' : 'Hide transcript'}
            </button>
          )}
          <button type="button" className="quiet-button" onClick={() => setReading(!reading)} aria-pressed={reading}>
            {reading ? <ColumnsIcon /> : <ReadIcon />}
            {reading ? 'Three columns' : 'Reading view'}
          </button>
        </div>
        <WhoWasThere meetingId={meeting.id} elsewhere={meeting.elsewhere} changed={segments} onPeople={setPeople} />
      </header>
      <Timeline
        meeting={meeting}
        notes={notes}
        decisions={writer.decisionTimes}
        onPick={pick}
        onNamed={(key, name) => setSegments((all) => all.map((s) => (s.speaker_key === key ? { ...s, speaker_name: name } : s)))}
        onChanged={() => void getMeeting(meeting.id).then((fresh) => fresh && setSegments(fresh.segments))}
      />
      {pageProblem && (
        <p className="summary-problem" role="alert">
          {pageProblem}
        </p>
      )}
      {notesOnly ? (
        <div className="columns notes-first">
          <div className="middle">
            <NoRecording meetingId={meeting.id} elsewhere={meeting.elsewhere} />
            <Notes meeting={meeting} focus={fresh} onSaved={notesSaved} people={people} />
            {/* Parity: once there is something to tidy, or a summary to show */}
            {(notes?.trim() || writer.text || writer.phase !== 'idle') && summarySheet}
          </div>
        </div>
      ) : (
        <div
          ref={columns}
          className={`columns split${hidden && !reading ? ' transcript-hidden' : ''}`}
          style={{ '--notes-fr': `${100 - split.share}fr`, '--transcript-fr': `${split.share}fr` } as React.CSSProperties}
        >
          <div className="middle">
            {summarySheet}
            <AskBox meetingId={meeting.id} segments={meeting.segments} onLine={goToTime} />
            <Notes meeting={meeting} focus={fresh} onSaved={notesSaved} people={people} />
          </div>
          {!hidden && !reading && <SplitBar share={split.share} onMove={split.set} columns={columns} />}
          {(!hidden || reading) && (
            <Transcript meetingId={meeting.id} segments={segments} lit={lit} locked={meeting.elsewhere} onChange={setSegments} parts={parts} createdAt={meeting.created_at} notes={notes} more={loading} />
          )}
        </div>
      )}
    </article>
  );
}


'use client';

// A saved meeting: its title and a small line of facts, who spoke when, the summary on a torn
// cream sheet, my notes on a peach slip, and the transcript beside them as a quiet document.
// The reading view folds the sidebar away and puts everything in one centred column.

import { useMemo, useRef, useState } from 'react';
import { useLibrary } from './Library';
import { Blocks } from './Markdown';
import { CalendarIcon, ClockIcon, ColumnsIcon, FolderIcon, ReadIcon } from './Icons';
import { LeafMark, Torn } from './Paper';
import { clock, dayDate, length, lineAt, speakerLabel, stretches } from '@/lib/format';
import { parseBlocks, sectionKind, sections, type Section } from '@/lib/markdown';
import type { Meeting, Segment } from '@/lib/types';

const speakerFill = (n: number, share = 0.5) => `color-mix(in srgb, rgb(var(--speaker-${n})) ${Math.round(share * 100)}%, rgb(var(--paper)))`;

function Summary({ text }: { text: string | null }) {
  const parts = useMemo(() => (text ? sections(parseBlocks(text)) : []), [text]);
  const intro = parts.filter((p) => p.title === null);
  const titled = parts.filter((p) => p.title !== null);
  const decisions = titled.find((p) => sectionKind(p.title) === 'decisions');
  const actions = titled.find((p) => sectionKind(p.title) === 'actions');
  // Decisions and action items side by side when there is room; the rest in order below
  const pair = decisions && actions ? [decisions, actions] : [];
  const rest = titled.filter((p) => !pair.includes(p));
  const part = (p: Section) => (
    <div key={p.title}>
      <h3 className="part-title">{p.title}</h3>
      <Blocks blocks={p.blocks} style={sectionKind(p.title) === 'decisions' ? 'dots' : sectionKind(p.title) === 'actions' ? 'tasks' : 'plain'} />
    </div>
  );
  return (
    <Torn tone="sheet" seed={2} label="Summary">
      <h2 className="section-title">Summary</h2>
      {!text && <p className="empty">No summary yet.</p>}
      {intro.map((p, i) => (
        <Blocks key={i} blocks={p.blocks} />
      ))}
      {pair.length > 0 && <div className="summary-parts pair">{pair.map(part)}</div>}
      {rest.length > 0 && <div className="summary-parts">{rest.map(part)}</div>}
    </Torn>
  );
}

function Notes({ text }: { text: string | null }) {
  const blocks = useMemo(() => (text ? parseBlocks(text) : []), [text]);
  return (
    <Torn tone="slip" seed={5} label="My notes">
      <h2 className="section-title">My notes</h2>
      {text ? <Blocks blocks={blocks} /> : <p className="empty">No notes.</p>}
    </Torn>
  );
}

function Transcript({ segments, lit }: { segments: Segment[]; lit: string | null }) {
  return (
    <section className="transcript" aria-label="Transcript">
      <h2 className="section-title">Transcript</h2>
      {segments.length === 0 ? (
        <p className="empty">No transcript.</p>
      ) : (
        <ol className="lines">
          {segments.map((s) => {
            const who = speakerLabel(s);
            return (
              <li key={s.id} id={`line-${s.id}`} className="line" data-lit={lit === s.id}>
                <time>{clock(s.start)}</time>
                <span className="who" title={who ?? undefined}>{who}</span>
                <span>{s.text}</span>
              </li>
            );
          })}
        </ol>
      )}
    </section>
  );
}

/** Who spoke when, across the whole meeting; a click goes to that moment in the transcript */
function Timeline({ meeting, onPick }: { meeting: Meeting; onPick: (s: Segment) => void }) {
  const [open, setOpen] = useState(true);
  const total = meeting.length_s;
  const parts = useMemo(() => stretches(meeting.segments, total), [meeting.segments, total]);
  const legend = useMemo(() => {
    const seen = new Map<string, number>();
    for (const p of parts) if (p.label && !seen.has(p.label)) seen.set(p.label, p.colour);
    return [...seen];
  }, [parts]);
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
            {legend.map(([label, colour]) => (
              <span key={label}>
                <i style={{ background: speakerFill(colour) }} />
                {label}
              </span>
            ))}
          </span>
        )}
      </div>
      {open && (
        <>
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

export function MeetingView({ meeting }: { meeting: Meeting }) {
  const { reading, setReading } = useLibrary();
  const [lit, setLit] = useState<string | null>(null);
  const timer = useRef<number | undefined>(undefined);
  const facts = [dayDate(meeting.created_at), length(meeting.length_s)];

  const pick = (s: Segment) => {
    document.getElementById(`line-${s.id}`)?.scrollIntoView({ block: 'center', behavior: 'smooth' });
    setLit(s.id);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setLit(null), 1800);
  };

  return (
    <article className="meeting" data-reading={reading}>
      <header className="meeting-head">
        <h1>{meeting.title}</h1>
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
          {meeting.folder && (
            <span>
              <FolderIcon />
              {meeting.folder.name}
              <LeafMark size={14} colour="rgb(var(--sage-leaf))" vein={false} />
            </span>
          )}
          {meeting.kind === 'thoughts' && <span>My thoughts</span>}
          <button type="button" className="quiet-button" style={{ marginLeft: 'auto' }} onClick={() => setReading(!reading)} aria-pressed={reading}>
            {reading ? <ColumnsIcon /> : <ReadIcon />}
            {reading ? 'Three columns' : 'Reading view'}
          </button>
        </div>
      </header>
      <Timeline meeting={meeting} onPick={pick} />
      <div className="columns">
        <div className="middle">
          <Summary text={meeting.summary_markdown} />
          <Notes text={meeting.notes_markdown} />
        </div>
        <Transcript segments={meeting.segments} lit={lit} />
      </div>
    </article>
  );
}


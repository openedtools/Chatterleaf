// Summaries and notes, drawn from the Markdown tree (never as HTML). Decisions get terracotta dots,
// action items an unticked box.

import { Fragment, type ReactNode } from 'react';
import type { Block, Inline } from '@/lib/markdown';

/** Goes to a moment of a meeting (seconds from the start; null for the meeting as a whole).
 *  `source` is the meeting's number in an answer across meetings. Returns false when the time
 *  is not one this page can go to, and it then stays plain text. */
export type OnTime = { go: (at: number | null, source?: number) => void; can?: (at: number | null, source?: number) => boolean; label?: (text: string, source?: number) => string };

function inline(nodes: Inline[], onTime?: OnTime): ReactNode {
  return nodes.map((n, i) => {
    switch (n.kind) {
      case 'text':
        return <Fragment key={i}>{n.text}</Fragment>;
      case 'strong':
        return <strong key={i}>{inline(n.children, onTime)}</strong>;
      case 'em':
        return <em key={i}>{inline(n.children, onTime)}</em>;
      case 'code':
        return <code key={i}>{n.text}</code>;
      case 'time':
        // A small quiet link to that moment in the transcript; plain text where there is none
        return onTime && (onTime.can?.(n.at, n.source) ?? true) ? (
          <button
            key={i}
            type="button"
            className="time-link"
            aria-label={onTime.label?.(n.text, n.source) ?? `Go to ${n.text} in the transcript`}
            onClick={() => onTime.go(n.at, n.source)}
          >
            {n.text}
          </button>
        ) : (
          <Fragment key={i}>[{n.text}]</Fragment>
        );
    }
  });
}

/** Parity: true for a line that comes from the person's own notes; the rest is drawn softer */
export type FromNotes = (line: Inline[]) => boolean;

export function Blocks({ blocks, style = 'plain', onTime, fromNotes }: { blocks: Block[]; style?: 'plain' | 'dots' | 'tasks'; onTime?: OnTime; fromNotes?: FromNotes }) {
  const source = (line: Inline[]) => (fromNotes ? (fromNotes(line) ? 'notes' : 'added') : undefined);
  const mark = (line: Inline[]) => (source(line) === 'notes' ? <span role="img" aria-label="From your notes: " /> : null);
  return (
    <div className="md">
      {blocks.map((b, i) => {
        switch (b.kind) {
          case 'heading':
            return b.level <= 3 ? <h3 key={i}>{inline(b.children, onTime)}</h3> : <h4 key={i}>{inline(b.children, onTime)}</h4>;
          case 'paragraph':
            return (
              <p key={i} data-source={source(b.children)}>
                {mark(b.children)}
                {inline(b.children, onTime)}
              </p>
            );
          case 'quote':
            return <blockquote key={i}>{inline(b.children, onTime)}</blockquote>;
          case 'rule':
            return <hr key={i} />;
          case 'list': {
            const tasks = style === 'tasks' || b.items.some((it) => it.task);
            const className = tasks ? 'tasks' : style === 'dots' && !b.ordered ? 'dots' : undefined;
            const items = b.items.map((it, j) => (
              <li key={j} data-source={source(it.children)}>
                {tasks && <span className="box" data-done={it.done} role="img" aria-label={it.done ? 'Done' : 'To do'} />}
                <span>
                  {mark(it.children)}
                  {inline(it.children, onTime)}
                </span>
              </li>
            ));
            return b.ordered && !tasks ? <ol key={i}>{items}</ol> : <ul key={i} className={className}>{items}</ul>;
          }
        }
      })}
    </div>
  );
}

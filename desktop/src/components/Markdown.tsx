// Summaries and notes, drawn from the Markdown tree (never as HTML). Decisions get terracotta dots,
// action items an unticked box.

import { Fragment, type ReactNode } from 'react';
import type { Block, Inline } from '@/lib/markdown';

/** Goes to a moment of the meeting (seconds from the start) */
export type OnTime = (at: number) => void;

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
        return onTime ? (
          <button key={i} type="button" className="time-link" aria-label={`Go to ${n.text} in the transcript`} onClick={() => onTime(n.at)}>
            {n.text}
          </button>
        ) : (
          <Fragment key={i}>[{n.text}]</Fragment>
        );
    }
  });
}

export function Blocks({ blocks, style = 'plain', onTime }: { blocks: Block[]; style?: 'plain' | 'dots' | 'tasks'; onTime?: OnTime }) {
  return (
    <div className="md">
      {blocks.map((b, i) => {
        switch (b.kind) {
          case 'heading':
            return b.level <= 3 ? <h3 key={i}>{inline(b.children, onTime)}</h3> : <h4 key={i}>{inline(b.children, onTime)}</h4>;
          case 'paragraph':
            return <p key={i}>{inline(b.children, onTime)}</p>;
          case 'quote':
            return <blockquote key={i}>{inline(b.children, onTime)}</blockquote>;
          case 'rule':
            return <hr key={i} />;
          case 'list': {
            const tasks = style === 'tasks' || b.items.some((it) => it.task);
            const className = tasks ? 'tasks' : style === 'dots' && !b.ordered ? 'dots' : undefined;
            const items = b.items.map((it, j) => (
              <li key={j}>
                {tasks && <span className="box" data-done={it.done} role="img" aria-label={it.done ? 'Done' : 'To do'} />}
                <span>{inline(it.children, onTime)}</span>
              </li>
            ));
            return b.ordered && !tasks ? <ol key={i}>{items}</ol> : <ul key={i} className={className}>{items}</ul>;
          }
        }
      })}
    </div>
  );
}

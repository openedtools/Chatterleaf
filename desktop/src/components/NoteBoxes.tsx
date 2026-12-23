'use client';

// Real tick boxes on the notes page. The notes stay plain text in the page's own text field, so
// saving, Undo and spelling work as they always do; this lies over it with the same words, unseen,
// so each box falls exactly on the mark that stands for it ("- [ ] ").

import { Fragment, memo } from 'react';
import { boxesIn, type Box } from '@/lib/typed';

export const NoteBoxes = memo(function NoteBoxes({ text, onTick }: { text: string; onTick: (box: Box) => void }) {
  const boxes = boxesIn(text);
  if (!boxes.length) return null;
  return (
    <div className="note-boxes">
      {boxes.map((box, i) => {
        const words = text.slice(box.words, box.end);
        return (
          <Fragment key={i}>
            <span aria-hidden="true">{text.slice(i ? boxes[i - 1].end : 0, box.mark)}</span>
            <span className="note-box">
              <span aria-hidden="true">{text.slice(box.mark, box.words)}</span>
              {/* The cursor stays where it is when a box is clicked */}
              <input type="checkbox" checked={box.done} aria-label={words.trim() || 'Nothing written yet'} onMouseDown={(e) => e.preventDefault()} onChange={() => onTick(box)} />
            </span>
            <span aria-hidden="true" data-done={box.done || undefined}>
              {words}
            </span>
          </Fragment>
        );
      })}
    </div>
  );
});

// Which lines of a summary come from the person's own notes (parity, F-NOTE-6), so they can stand
// out from what the model added. A line counts when it holds most of the telling words of one
// line of the notes, or when most of its own telling words are in one. Marks, punctuation, times and everyday words are left out of it, and a note
// of a single telling word is too little to go by. Plain functions, tested with bun.

import type { Inline } from './markdown';

/** This share of the telling words must be in both */
const SHARE = 0.6;
const LEAST = 2;

const EVERYDAY = new Set(
  (
    'a an and are as at be been but by can could did do does for from get had has have he her his i if in into is it its let may me more most my need needs new no not of on or our out over she should so some than that the their them then there they this to up us was we were what when which who will with would you your also about after all any ' +
    'der die das den dem des ein eine einen einem und oder aber ist sind war im in am an auf mit von zu zum zur nicht wir sie er es ich für ' +
    'le la les un une des du de et ou est sont dans sur pour par avec que qui ne pas nous vous il elle ' +
    'el los las una unos unas y o es son en con por para del al no que se su'
  ).split(' '),
);

const WIDE = /[\u3040-\u30ff\u3400-\u9fff]+/gu;

/** The telling words of a line; Chinese and Japanese, written without spaces, in pairs of letters */
export function telling(line: string): Set<string> {
  const text = line
    .toLocaleLowerCase()
    .normalize('NFKC')
    .replace(/\[(?:m\d+ )?\d+(?::\d{2}){1,2}\]/g, ' ')
    .replace(/^\s*(?:[-*+>#]+|\d+[.)])\s+(?:\[[ x]\]\s+)?/, '');
  const out = new Set<string>();
  for (const run of text.match(WIDE) ?? []) for (let i = 0; i + 1 < run.length; i += 1) out.add(run.slice(i, i + 2));
  for (const word of text.replace(WIDE, ' ').match(/[\p{L}\p{N}]+/gu) ?? []) {
    if (EVERYDAY.has(word) || (word.length < 2 && !/\p{N}/u.test(word))) continue;
    // "benches" and "bench" are the same point
    out.add(word.length > 4 ? word.replace(/(?:ches|shes|sses|xes)$/, (e) => e.slice(0, -2)).replace(/([^s])s$/, '$1') : word);
  }
  return out;
}

/** A line's plain words, without the times in it */
export function plainWords(line: Inline[]): string {
  return line.map((n) => (n.kind === 'text' || n.kind === 'code' ? n.text : n.kind === 'time' ? ' ' : plainWords(n.children))).join('');
}

/** A test for "does this line come from the notes?", or null when the notes give nothing to go by */
export function noteMatcher(notes: string | null | undefined): ((line: string) => boolean) | null {
  const points = (notes ?? '')
    .split('\n')
    .map(telling)
    .filter((words) => words.size >= LEAST);
  if (points.length === 0) return null;
  return (line) => {
    const words = telling(line);
    return points.some((p) => {
      let shared = 0;
      for (const w of p) if (words.has(w)) shared += 1;
      if (shared >= p.size * SHARE) return shared >= LEAST;
      // A long note cut to its point: three words or more, and most of the line
      return shared > LEAST && shared >= words.size * SHARE;
    });
  };
}

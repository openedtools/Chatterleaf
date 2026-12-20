// A small Markdown reader for summaries and notes: headings, paragraphs, lists (with task boxes),
// quotes, rules, and bold, italic and code inside a line. It builds a tree, never HTML, so nothing
// in a note can run or load anything. Links show their text only.

export type Inline =
  | { kind: 'text'; text: string }
  | { kind: 'strong'; children: Inline[] }
  | { kind: 'em'; children: Inline[] }
  | { kind: 'code'; text: string }
  /** A moment in the meeting, written "[7:10]" (seconds from the start in `at`); across
   *  meetings "[M2 7:10]" or "[M2]", `source` being the meeting's number */
  | { kind: 'time'; text: string; at: number | null; source?: number };

export type ListItem = { task: boolean; done: boolean; children: Inline[] };

export type Block =
  | { kind: 'heading'; level: number; children: Inline[] }
  | { kind: 'paragraph'; children: Inline[] }
  | { kind: 'list'; ordered: boolean; items: ListItem[] }
  | { kind: 'quote'; children: Inline[] }
  | { kind: 'rule' };

const HEADING = /^(#{1,6})\s+(.*?)\s*#*\s*$/;
const BULLET = /^\s*[-*+]\s+(.*)$/;
const NUMBERED = /^\s*\d+[.)]\s+(.*)$/;
const TASK = /^\[([ xX])\]\s+(.*)$/;
const QUOTE = /^\s*>\s?(.*)$/;
const RULE = /^\s*([-*_])(\s*\1){2,}\s*$/;

function item(text: string): ListItem {
  const task = TASK.exec(text);
  if (task) return { task: true, done: task[1] !== ' ', children: parseInline(task[2]) };
  return { task: false, done: false, children: parseInline(text) };
}

export function parseBlocks(text: string): Block[] {
  const lines = text.replace(/\r\n?/g, '\n').split('\n');
  const blocks: Block[] = [];
  let paragraph: string[] = [];
  const flush = () => {
    if (paragraph.length) blocks.push({ kind: 'paragraph', children: parseInline(paragraph.join(' ')) });
    paragraph = [];
  };
  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i];
    if (!line.trim()) {
      flush();
      continue;
    }
    if (RULE.test(line)) {
      flush();
      blocks.push({ kind: 'rule' });
      continue;
    }
    const heading = HEADING.exec(line);
    if (heading) {
      flush();
      blocks.push({ kind: 'heading', level: heading[1].length, children: parseInline(heading[2]) });
      continue;
    }
    const quote = QUOTE.exec(line);
    if (quote) {
      flush();
      const parts = [quote[1]];
      while (i + 1 < lines.length && QUOTE.test(lines[i + 1])) parts.push(QUOTE.exec(lines[++i])![1]);
      blocks.push({ kind: 'quote', children: parseInline(parts.join(' ').trim()) });
      continue;
    }
    const ordered = NUMBERED.test(line);
    if (ordered || BULLET.test(line)) {
      flush();
      const pattern = ordered ? NUMBERED : BULLET;
      const items: ListItem[] = [];
      let current: string[] = [pattern.exec(line)![1]];
      while (i + 1 < lines.length) {
        const next = lines[i + 1];
        const more = pattern.exec(next);
        if (more) {
          items.push(item(current.join(' ')));
          current = [more[1]];
        } else if (next.trim() && /^\s{2,}/.test(next) && !BULLET.test(next) && !NUMBERED.test(next)) {
          // An indented line continues the item above
          current.push(next.trim());
        } else break;
        i += 1;
      }
      items.push(item(current.join(' ')));
      blocks.push({ kind: 'list', ordered, items });
      continue;
    }
    paragraph.push(line.trim());
  }
  flush();
  return blocks;
}

/** Bold, italic and code within one line; links become their text */
export function parseInline(text: string): Inline[] {
  const out: Inline[] = [];
  let plain = '';
  const push = (...nodes: Inline[]) => {
    if (plain) out.push({ kind: 'text', text: plain });
    plain = '';
    out.push(...nodes);
  };
  let i = 0;
  while (i < text.length) {
    const rest = text.slice(i);
    if (rest[0] === '\\' && rest.length > 1 && /[\\`*_[\]()#>+.!-]/.test(rest[1])) {
      plain += rest[1];
      i += 2;
      continue;
    }
    if (rest[0] === '`') {
      const end = rest.indexOf('`', 1);
      if (end > 1) {
        push({ kind: 'code', text: rest.slice(1, end) });
        i += end + 1;
        continue;
      }
    }
    const strong = /^(\*\*|__)(?=\S)([\s\S]*?\S)\1/.exec(rest);
    if (strong) {
      push({ kind: 'strong', children: parseInline(strong[2]) });
      i += strong[0].length;
      continue;
    }
    const em = /^(\*|_)(?=\S)([\s\S]*?\S)\1(?!\1)/.exec(rest);
    // An underscore inside a word (snake_case) is not emphasis
    if (em && !(em[1] === '_' && /\w/.test(text[i - 1] ?? ''))) {
      push({ kind: 'em', children: parseInline(em[2]) });
      i += em[0].length;
      continue;
    }
    const time = /^\[(?:M(\d{1,2})(?:,? ))?(?:at )?((?:\d{1,2}:)?\d{1,2}:\d{2})\](?!\()/.exec(rest);
    if (time) {
      const parts = time[2].split(':').map(Number);
      const at = parts.reduce((sum, n) => sum * 60 + n, 0);
      push(time[1] ? { kind: 'time', text: `M${time[1]} ${time[2]}`, at, source: Number(time[1]) } : { kind: 'time', text: time[2], at });
      i += time[0].length;
      continue;
    }
    const source = /^\[M(\d{1,2})\](?!\()/.exec(rest);
    if (source) {
      push({ kind: 'time', text: `M${source[1]}`, at: null, source: Number(source[1]) });
      i += source[0].length;
      continue;
    }
    const link = /^\[([^\]]+)\]\([^)\s]*\)/.exec(rest);
    if (link) {
      push(...parseInline(link[1]));
      i += link[0].length;
      continue;
    }
    plain += rest[0];
    i += 1;
  }
  if (plain) out.push({ kind: 'text', text: plain });
  return out;
}

/** A summary cut at its headings: the text before the first heading, then each titled part */
export type Section = { title: string | null; blocks: Block[] };

export function plainText(nodes: Inline[]): string {
  return nodes.map((n) => (n.kind === 'text' || n.kind === 'code' || n.kind === 'time' ? n.text : plainText(n.children))).join('');
}

export function sections(blocks: Block[]): Section[] {
  const out: Section[] = [{ title: null, blocks: [] }];
  for (const b of blocks) {
    if (b.kind === 'heading' && b.level <= 3) out.push({ title: plainText(b.children), blocks: [] });
    else out[out.length - 1].blocks.push(b);
  }
  return out.filter((s) => s.title !== null || s.blocks.length > 0);
}

/** The kind of part a summary heading names, for how it is drawn */
export function sectionKind(title: string | null): 'decisions' | 'actions' | 'other' {
  if (!title) return 'other';
  if (/decision|décision|decisión|decisione|decisão|entscheid|beschluss|besluit|beslut|päätö|decyzj|rozhodnut|решени/i.test(title)) return 'decisions';
  if (/action|next step|to.?do|task/i.test(title)) return 'actions';
  return 'other';
}

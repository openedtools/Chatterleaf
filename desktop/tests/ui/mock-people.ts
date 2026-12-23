// The commands of the People package (parity): the map, a person's links, name and words, topics,
// and a folder's exported files. Answered beside mock-core.ts and mock-ae5b.ts (call those first)
// from a small made-up club. `window.__people.calls` lists what was asked;
// `window.__people.emit(event)` sends a topics event as the core would.

import type { Page } from '@playwright/test';

export type PeopleOptions = {
  /** Nobody named, no meetings to draw */
  empty?: boolean;
  /** This many more guests, all in one big meeting */
  crowd?: number;
  /** The Markdown export is on */
  exported?: boolean;
  /** Why showing a folder's files is refused */
  filesProblem?: string;
  /** Who "This is me" is */
  me?: string;
  /** Promises from typed notes: one late, one that nobody is named for */
  typed?: boolean;
  /** Why ticking a note's line is refused */
  tickProblem?: string;
  /** Hold each answer about topics' finding until the test sends events */
  holdFind?: boolean;
};

export async function mockPeople(page: Page, options: PeopleOptions = {}) {
  await page.addInitScript((o: PeopleOptions) => {
    type Person = { id: string; name: string; meetings: number; last_met: string | null; is_me: boolean };
    type Core = { emit: (event: string, payload: unknown) => void; people: Person[]; meetings: Record<string, { id: string; title: string; created_at: string | null; segments: { id: string; text: string; start: number | null; speaker_name: string | null }[] } | undefined> };
    type Ask = { from: string | null; to: string | null; folder: string | null; at_least?: number; mentions?: boolean; hide_me?: boolean };
    type More = (cmd: string, args: Record<string, unknown>, core: Core) => [unknown] | undefined;
    const w = window as unknown as Record<string, unknown> & { __more?: More; __TAURI_INTERNALS__: { invoke: (cmd: string, args: Record<string, unknown>) => Promise<unknown> } };
    const calls: { cmd: string; args: Record<string, unknown> }[] = [];
    let emit: Core['emit'] = () => {};
    w.__people = { calls, emit: (e: unknown) => emit('topics', e) };

    const GARDEN = 'folder-garden-club';
    const POND = 'folder-pond-watch';
    const extras: Person[] = [
      ['person-alex', 'Alex Morgan', 3],
      ['person-robin', 'Robin Vale', 2],
      ['person-jo', 'Jo Hartwell-Featherstone', 1],
      ...Array.from({ length: o.crowd ?? 0 }, (_, i) => [`person-guest-${i}`, `Guest ${i + 1}`, 1]),
    ].map(([id, name, meetings]) => ({ id: id as string, name: name as string, meetings: meetings as number, last_met: '2026-11-12T10:00:00.000Z', is_me: id === o.me }));
    const all = o.empty
      ? []
      : [
          { id: 'meeting-pond-committee', title: 'Pond committee', created_at: '2026-11-12T10:00:00.000Z', folder: GARDEN, who: ['person-lou', 'person-priya', 'person-sam', 'person-alex'], said: [['person-lou', 'person-robin']] },
          { id: 'meeting-planting-plan', title: 'Planting plan', created_at: '2026-10-29T18:15:00.000Z', folder: GARDEN, who: ['person-lou', 'person-alex'], said: [] },
          { id: 'meeting-show-prep', title: 'Show prep', created_at: '2026-10-15T17:30:00.000Z', folder: GARDEN, who: ['person-lou', 'person-alex', 'person-robin'], said: [['person-alex', 'person-priya']] },
          { id: 'meeting-heron', title: 'Heron sighting follow-up', created_at: '2026-08-05T16:30:00.000Z', folder: null, who: [], said: [] },
          { id: 'meeting-lily-pads', title: 'Lily pad survey', created_at: '2026-07-19T08:45:00.000Z', folder: POND, who: ['person-robin', 'person-jo', ...extras.slice(3).map((p) => p.id)], said: [] },
        ];
    const met = (m: (typeof all)[number]) => ({ id: m.id, title: m.title, created_at: m.created_at });
    const inside = (a: Ask) => all.filter((m) => (!a.from || m.created_at >= a.from) && (!a.to || m.created_at < a.to) && (!a.folder || (a.folder === 'none' ? !m.folder : m.folder === a.folder)));
    const nameOf = (c: Core, id: string) => [...c.people, ...extras].find((p) => p.id === id)?.name ?? id;

    const map = (a: Ask, c: Core) => {
      const chosen = inside(a);
      const me = [...c.people, ...extras].find((p) => p.is_me) ?? null;
      const shown = (id: string) => !(a.hide_me && me?.id === id);
      const people = new Map<string, { id: string; name: string; meetings: number; folder_id: string | null }>();
      const add = (id: string, n: number, folder: string | null) => {
        const p = people.get(id) ?? { id, name: nameOf(c, id), meetings: 0, folder_id: folder };
        p.meetings += n;
        people.set(id, p);
      };
      const lines = new Map<string, { a: string; b: string; together: ReturnType<typeof met>[]; mentioned: ReturnType<typeof met>[] }>();
      const line = (x: string, y: string) => {
        const [p, q] = [x, y].sort();
        const l = lines.get(`${p} ${q}`) ?? { a: p, b: q, together: [], mentioned: [] };
        lines.set(`${p} ${q}`, l);
        return l;
      };
      for (const m of chosen) {
        const who = m.who.filter(shown);
        for (const id of who) add(id, 1, m.folder);
        who.forEach((x, i) => who.slice(i + 1).forEach((y) => line(x, y).together.push(met(m))));
        if (a.mentions) for (const [x, y] of m.said) if (shown(x) && shown(y)) (add(y, 0, m.folder), line(x, y).mentioned.push(met(m)));
      }
      const most = [...people.values()].sort((x, y) => y.meetings - x.meetings || x.name.localeCompare(y.name));
      const first = new Set(most.slice(0, 40).map((p) => p.id));
      const kept = [...lines.values()].filter((l) => first.has(l.a) && first.has(l.b)).map((l) => (l.together.length < (a.at_least ?? 1) ? { ...l, together: [] } : l)).filter((l) => l.together.length || l.mentioned.length);
      const linked = (id: string) => (a.at_least ?? 1) <= 1 || kept.some((l) => l.a === id || l.b === id);
      const out = most.filter((p) => first.has(p.id) && linked(p.id));
      return {
        people: out, lines: kept, left_out: Math.max(most.length - 40, 0), apart: first.size - out.length, meetings: chosen.length, unnamed: chosen.filter((m) => !m.who.length).length,
        shared_names: 0, cut: false, owners: out.length ? [{ name: 'The treasurer', meetings: 1 }] : [], me: me && { id: me.id, name: me.name },
      };
    };

    // Topics by meeting, as the core keeps them
    const topics = new Map<string, { topic: string; by_person: boolean }[]>(
      o.empty ? [] : [
        ['meeting-pond-committee', [{ topic: 'Pond liner', by_person: false }, { topic: 'Seed swap', by_person: true }]],
        ['meeting-planting-plan', [{ topic: 'Seed swap', by_person: true }]],
        ['meeting-show-prep', [{ topic: 'Summer show', by_person: false }]],
      ],
    );
    const same = (x: string, y: string) => x.trim().toLowerCase() === y.trim().toLowerCase();
    const having = (t: string) => all.filter((m) => topics.get(m.id)?.some((x) => same(x.topic, t)));
    const topicList = (a: Ask, c: Core) => {
      const chosen = inside(a);
      const names = [...new Set(chosen.flatMap((m) => (topics.get(m.id) ?? []).map((t) => t.topic)))].sort();
      return {
        topics: names.map((t) => {
          const here = having(t).filter((m) => chosen.includes(m));
          return {
            topic: t, by_person: here.some((m) => topics.get(m.id)!.some((x) => same(x.topic, t) && x.by_person)), meetings: here.map(met),
            people: [...new Set(here.flatMap((m) => m.who))].map((id) => ({ id, name: nameOf(c, id) })), outside: having(t).length - here.length,
          };
        }),
        meetings: chosen.length, waiting: chosen.filter((m) => !topics.has(m.id)).length,
      };
    };

    const vow = (n: number, task: string, by: [string | null, string][], due: string | null = null, at: number | null = null) => ({ task, by: by.map(([id, name]) => ({ id, name })), due, at, meeting: met(all[n]) });
    const promises = o.empty ? [] : [
      vow(0, 'Order the pond liner', [['person-lou', 'Lou']], 'Friday', 337),
      vow(0, 'Send Lou the bench prices', [['person-alex', 'Alex Morgan']], null, 430),
      vow(0, 'Arrange the tap repair by the gate', [['person-priya', 'Priya']], '1 December', 903),
      vow(1, 'Write the board note', [['person-lou', 'Lou']]),
      vow(2, 'Book the hall for the show', [['person-alex', 'Alex Morgan'], ['person-robin', 'Robin Vale']]),
      vow(2, 'Pay the deposit', [[null, 'The treasurer']]),
      vow(4, 'Count the lily pads again', [['person-robin', 'Robin Vale']]),
    ];

    if (o.typed) {
      promises.unshift(
        { ...vow(0, 'Send the budget', [['person-alex', 'Alex Morgan']], 'Friday'), line: 'me: Send the budget by Friday', nth: 0, done: false } as (typeof promises)[number],
        { ...vow(0, 'Water the ferns', [['person-lou', 'Lou']]), line: 'Lou: Water the ferns', nth: 0, done: true } as (typeof promises)[number],
        vow(0, 'Find a new shed key', []),
      );
    }
    const there = new Map<string, { key: string; person_id: string; name: string; lines: number; voice: boolean }[]>();

    const before = w.__more;
    const mine: More = (cmd, args, c) => {
      emit = c.emit;
      const a = (args.ask ?? args.which) as Ask;
      switch (cmd) {
        case 'markdown_on':
          return [o.exported ?? false];
        case 'markdown_show_folder':
          calls.push({ cmd, args });
          if (o.filesProblem) throw o.filesProblem;
          return [null];
        case 'people_map':
          calls.push({ cmd, args });
          return [map(a, c)];
        case 'person_links': {
          if (args.personId !== 'person-lou') return [{ meets: [], committed: [], mentioned: [], more_mentions: 0, shared_names: 0, talks_about: [] }];
          const pond = met(all[0]);
          return [
            {
              meets: [{ id: 'person-alex', name: 'Alex Morgan', meetings: 3 }, { id: 'person-priya', name: nameOf(c, 'person-priya'), meetings: 1 }],
              committed: [{ task: 'Order the pond liner', due: 'Friday', at: 337, meeting: pond }, { task: 'Write the board note', due: null, at: null, meeting: met(all[1]) }],
              mentioned: [{ line_id: 'said-of-lou', meeting_id: pond.id, meeting_title: pond.title, meeting_created_at: pond.created_at, text: 'Lou has the key to the shed.', start: 61 }],
              more_mentions: 0,
              shared_names: 1,
              talks_about: [{ topic: 'Seed swap', meetings: 2 }, { topic: 'Pond liner', meetings: 1 }],
            },
          ];
        }
        case 'promises_all':
          return [{ promises, me: { id: 'person-alex', name: 'Alex Morgan' } }];
        case 'before_meeting': {
          calls.push({ cmd, args });
          const ids = args.people as string[];
          const by = (id: string) => promises.filter((p) => p.by.some((b) => b.id === id));
          const both = all.filter((m) => ids.every((id) => (m.who as string[]).includes(id)));
          return [{
            people: ids.map((id) => ({ id, name: nameOf(c, id) })), me: { id: 'person-alex', name: 'Alex Morgan' }, times: both.length,
            earlier: both.slice(0, 3).map((m, i) => ({ meeting: met(m), decisions: i === 0 ? ['Buy two benches for the pond.', 'Fix the water tap by the gate.'] : [], notes: i === 0 && o.typed ? ['Frost is late this year'] : [] })),
            theirs: ids.flatMap(by), yours: both.length ? by('person-alex') : [], topics: both.length ? [{ topic: 'Seed swap', meetings: 2 }, { topic: 'Pond liner', meetings: 1 }] : [],
          }];
        }
        case 'speakers_list':
          return [structuredClone(there.get(args.meetingId as string) ?? [])];
        case 'attendee_add': {
          calls.push({ cmd, args });
          const id = args.meetingId as string;
          const now = there.get(id) ?? [];
          const name = String(args.name).trim();
          if (!now.some((p) => same(p.name, name))) now.push({ key: `S${now.length + 1}`, person_id: `person-${name.toLowerCase()}`, name, lines: 0, voice: false });
          there.set(id, now);
          return [structuredClone(now)];
        }
        case 'attendee_remove': {
          calls.push({ cmd, args });
          const id = args.meetingId as string;
          there.set(id, (there.get(id) ?? []).filter((p) => p.key !== args.key));
          return [structuredClone(there.get(id))];
        }
        case 'note_tick':
          calls.push({ cmd, args });
          if (o.tickProblem) throw o.tickProblem;
          return [null];
        case 'person_said': {
          calls.push({ cmd, args });
          const name = nameOf(c, args.personId as string);
          const lines = Object.values(c.meetings).flatMap((m) =>
            (m?.segments ?? []).filter((l) => l.speaker_name === name && l.text.toLowerCase().includes(String(args.query).toLowerCase())).map((l) => ({ line_id: l.id, meeting_id: m!.id, meeting_title: m!.title, meeting_created_at: m!.created_at, text: l.text, start: l.start ?? 0 })),
          );
          return [{ lines, total: lines.length }];
        }
        case 'person_rename': {
          calls.push({ cmd, args });
          const name = String(args.name).trim();
          if ([...c.people, ...extras].some((p) => p.id !== args.personId && same(p.name, name))) throw `There is already someone called ${name}. If they are the same person, use \u201cSame person as\u201d.`;
          c.people.find((p) => p.id === args.personId)!.name = name;
          return [name];
        }
        case 'person_remove': {
          calls.push({ cmd, args });
          const at = c.people.findIndex((p) => p.id === args.personId);
          return [c.people.splice(at, 1)[0].meetings];
        }
        case 'topics_list':
          return [topicList(a, c)];
        case 'topic_use': {
          const there = [...topics.values()].flat().find((t) => same(t.topic, args.topic as string));
          const n = having(args.topic as string);
          return [{ topic: there?.topic ?? null, meetings: n.length, outside: n.filter((m) => !inside(a).includes(m)).length }];
        }
        case 'topic_rename': {
          calls.push({ cmd, args });
          const n = having(args.from as string);
          for (const m of n) {
            const rest = topics.get(m.id)!.filter((t) => !same(t.topic, args.from as string) && !same(t.topic, args.to as string));
            topics.set(m.id, [...rest, { topic: String(args.to).trim(), by_person: true }]);
          }
          return [n.length];
        }
        case 'topic_remove': {
          calls.push({ cmd, args });
          const n = having(args.topic as string);
          for (const m of n) topics.set(m.id, topics.get(m.id)!.filter((t) => !same(t.topic, args.topic as string)));
          return [n.length];
        }
        case 'topics_find': {
          calls.push({ cmd, args });
          const ask = inside(a).filter((m) => args.again || !topics.has(m.id));
          for (const m of ask) if (!topics.has(m.id)) topics.set(m.id, [{ topic: 'Heron visits', by_person: false }]);
          if (!o.holdFind) setTimeout(() => emit('topics', { state: 'done', looked: ask.length, of: ask.length }), 50);
          return [ask.length];
        }
        case 'topics_now':
          return [null];
        case 'topics_stop':
          calls.push({ cmd, args });
          return [true];
        default:
          return before?.(cmd, args, c);
      }
    };
    w.__more = mine;
    const inner = w.__TAURI_INTERNALS__.invoke;
    w.__TAURI_INTERNALS__.invoke = async (cmd, args) => {
      if (cmd === 'people_list') return o.empty ? [] : [...((await inner(cmd, args)) as Person[]), ...extras];
      return inner(cmd, args);
    };
  }, options);
}

export const peopleCalls = (page: Page, cmd: string) => page.evaluate((c) => (window as unknown as { __people: { calls: { cmd: string; args: Record<string, unknown> }[] } }).__people.calls.filter((x) => x.cmd === c).map((x) => x.args), cmd);
export const topicsEvent = (page: Page, e: unknown) => page.evaluate((x) => (window as unknown as { __people: { emit: (e: unknown) => void } }).__people.emit(x), e);

// The people map (parity, People): the core's answers (desktop/src-tauri/src/people_links.rs and
// topics.rs), where to draw everyone, and the words for screen readers and the notes under the
// map. The drawing is worked out here, without a graph library: people push each other apart,
// lines pull, and the same answer always gives the same picture.

import { invoke } from '@tauri-apps/api/core';
import type { PersonLine } from './speakers';

export type Which = { from: string | null; to: string | null; folder: string | null };
export type MapAsk = Which & { at_least: number; mentions: boolean; hide_me: boolean };
export type Met = { id: string; title: string; created_at: string | null };
export type MapPerson = { id: string; name: string; meetings: number; folder_id: string | null };
export type MapLine = { a: string; b: string; together: Met[]; mentioned: Met[] };
export type PeopleMap = {
  people: MapPerson[];
  lines: MapLine[];
  left_out: number;
  apart: number;
  meetings: number;
  unnamed: number;
  shared_names: number;
  cut: boolean;
  owners: { name: string; meetings: number }[];
  me: { id: string; name: string } | null;
};

export type Commitment = { task: string; due: string | null; at: number | null; meeting: Met };
export type PersonLinks = {
  meets: { id: string; name: string; meetings: number }[];
  committed: Commitment[];
  mentioned: PersonLine[];
  more_mentions: number;
  shared_names: number;
  talks_about: { topic: string; meetings: number }[];
};

export type Topic = { topic: string; by_person: boolean; meetings: Met[]; people: { id: string; name: string }[]; outside: number };
export type TopicsView = { topics: Topic[]; meetings: number; waiting: number };
export type TopicUse = { topic: string | null; meetings: number; outside: number };
export type TopicsEvent = { state: 'looking' | 'done' | 'stopped' | 'failed'; looked: number; of: number; message?: string };

export const peopleMap = (ask: MapAsk) => invoke<PeopleMap>('people_map', { ask });
export const personLinks = (personId: string) => invoke<PersonLinks | null>('person_links', { personId });
export const personSaid = (personId: string, query: string) => invoke<{ lines: PersonLine[]; total: number }>('person_said', { personId, query });
export const renamePerson = (personId: string, name: string) => invoke<string>('person_rename', { personId, name });
/** How many meetings no longer name them */
export const removePerson = (personId: string) => invoke<number>('person_remove', { personId });

export const TOPICS_EVENT = 'topics';
export const topicsList = (which: Which) => invoke<TopicsView>('topics_list', { which });
export const topicUse = (topic: string, which: Which) => invoke<TopicUse>('topic_use', { topic, which });
export const renameTopic = (from: string, to: string) => invoke<number>('topic_rename', { from, to });
export const removeTopic = (topic: string) => invoke<number>('topic_remove', { topic });
/** How many meetings will be asked about */
export const findTopics = (which: Which, again: boolean) => invoke<number>('topics_find', { which, again });
export const topicsNow = () => invoke<TopicsEvent | null>('topics_now');
export const stopTopics = () => invoke<boolean>('topics_stop');

export const meetingHref = (id: string, at?: number | null) => `/meeting/?id=${encodeURIComponent(id)}${at != null ? `&t=${Math.floor(at)}` : ''}`;
export const personHref = (id: string) => `/people/?id=${encodeURIComponent(id)}`;

// ===== The choice of meetings =====

/** The folder choice for meetings in no folder, as the core knows it */
export const NO_FOLDER = 'none';

/** What the filters hold: days as a date field gives them ("2026-11-03", or empty) */
export type Filters = { from: string; to: string; folder: string; atLeast: number; mentions: boolean; hideMe: boolean };
export const EVERYTHING: Filters = { from: '', to: '', folder: '', atLeast: 1, mentions: true, hideMe: true };

/** The start of a day on this computer's clock, `later` days on; null for no or a half-typed date */
function dayStart(day: string, later = 0): string | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(day);
  // While a year is being typed the field gives "0002"
  if (!m || Number(m[1]) < 1900) return null;
  const d = new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3]) + later);
  return Number.isNaN(d.getTime()) ? null : d.toISOString();
}

/** Both days count whole, so the end is the start of the day after */
export function whichOf(f: Filters): Which {
  return { from: dayStart(f.from), to: dayStart(f.to, 1), folder: f.folder || null };
}

// ===== Words =====

export const count = (n: number, one: string, many = `${one}s`) => `${n.toLocaleString('en-US')} ${n === 1 ? one : many}`;

export const personLabel = (p: MapPerson) => `${p.name}, ${p.meetings ? count(p.meetings, 'meeting') : 'no meetings here, only mentioned'}`;

export function lineLabel(kind: 'together' | 'mentioned', a: string, b: string, meetings: number): string {
  return kind === 'together' ? `${a} and ${b}: ${count(meetings, 'meeting')} together` : `${a} and ${b}: one mentioned the other in ${count(meetings, 'meeting')}`;
}

/** What the map covers and leaves out, one sentence each */
export function mapNotes(map: PeopleMap, atLeast: number): string[] {
  const out: string[] = [];
  if (map.left_out > 0) out.push(`These are the ${map.people.length} people met most. ${count(map.left_out, 'more person is', 'more people are')} left out.`);
  if (map.apart > 0) out.push(`${count(map.apart, 'person has', 'people have')} no one they met ${atLeast} times or more, so they are not shown.`);
  if (map.unnamed > 0) out.push(`${count(map.unnamed, 'meeting has', 'meetings have')} no named speakers.`);
  if (map.shared_names > 0) out.push(`${count(map.shared_names, 'other mention')} could mean more than one person, so ${map.shared_names === 1 ? 'it is' : 'they are'} not drawn.`);
  if (map.cut) out.push('There are too many lines to read them all for mentions, so the oldest meetings were left out of that.');
  if (map.owners.length > 0) {
    const named = map.owners.slice(0, 6).map((o) => o.name);
    const more = map.owners.length - named.length;
    out.push(`Summaries also give tasks to ${named.join(', ')}${more > 0 ? ` and ${more} more` : ''}, who ${map.owners.length === 1 ? 'is' : 'are'} not in People.`);
  }
  return out;
}

// ===== The drawing =====

export type Spot = { id: string; x: number; y: number; r: number };

/** A person's circle: its area grows with their meetings; in a crowd all are smaller */
export function radius(meetings: number, most: number, people = 1): number {
  const room = Math.min(1, Math.max(0.6, Math.sqrt(14 / Math.max(people, 1))));
  return (12 + 18 * Math.sqrt(Math.max(meetings, 0) / Math.max(most, 1))) * room;
}

/** A line's width for this many meetings */
export function lineWidth(meetings: number): number {
  return Math.min(1.5 + 1.7 * Math.sqrt(meetings - 1 || 0), 8);
}

/** Room for a name under each circle, and at the edges */
const NAME = { height: 20, width: 84 };
const ROUNDS = 260;

/** How tall the map is at this width: calm for a few people, room enough for forty */
export function mapHeight(people: number, W: number): number {
  return Math.round(Math.max(360, Math.min(W * 0.58, 520), (people * NAME.width * 74) / W / 0.5));
}

/** Where everyone stands in a W by H box */
export function arrange(people: Pick<MapPerson, 'id' | 'meetings'>[], lines: Pick<MapLine, 'a' | 'b' | 'together'>[], W: number, H: number): Spot[] {
  const most = Math.max(1, ...people.map((p) => p.meetings));
  // Begin on a spiral, those met most in the middle: no chance, so no two pictures differ
  const spots = people.map((p, i) => {
    const turn = i * 2.39996;
    const out = Math.sqrt((i + 0.3) / people.length) * 0.44;
    return { id: p.id, r: radius(p.meetings, most, people.length), x: W * (0.5 + out * Math.cos(turn)), y: H * (0.5 + out * Math.sin(turn)) };
  });
  const place = new Map(spots.map((s, i) => [s.id, i]));
  const pulls = lines.flatMap((l) => {
    const [a, b] = [place.get(l.a), place.get(l.b)];
    return a == null || b == null ? [] : [{ a, b, strength: l.together.length ? 1 + Math.min(Math.log2(l.together.length), 3) * 0.35 : 0.4 }];
  });
  const ease = Math.sqrt((W * H) / Math.max(people.length, 1)) * 0.72;
  const keepIn = (s: Spot) => {
    const side = Math.max(s.r, NAME.width / 2) + 4;
    s.x = Math.min(Math.max(s.x, side), W - side);
    s.y = Math.min(Math.max(s.y, s.r + 6), H - s.r - NAME.height - 4);
  };
  for (let round = 0; round < ROUNDS; round += 1) {
    const heat = Math.min(W, H) * 0.08 * (1 - round / ROUNDS);
    const move = spots.map((s) => ({ x: (W / 2 - s.x) * 0.02, y: (H / 2 - s.y) * 0.02 * (W / H) }));
    for (let i = 0; i < spots.length; i += 1) {
      for (let j = i + 1; j < spots.length; j += 1) {
        const dx = spots[i].x - spots[j].x || (i - j) * 0.01;
        const dy = spots[i].y - spots[j].y || 0.01;
        const d = Math.max(Math.hypot(dx, dy), 1);
        const push = (ease * ease) / d / d;
        move[i].x += dx * push;
        move[i].y += dy * push;
        move[j].x -= dx * push;
        move[j].y -= dy * push;
      }
    }
    for (const { a, b, strength } of pulls) {
      const dx = spots[a].x - spots[b].x;
      const dy = spots[a].y - spots[b].y;
      const pull = (Math.hypot(dx, dy) / ease) * strength;
      move[a].x -= dx * pull;
      move[a].y -= dy * pull;
      move[b].x += dx * pull;
      move[b].y += dy * pull;
    }
    spots.forEach((s, i) => {
      const length = Math.max(Math.hypot(move[i].x, move[i].y), 0.001);
      const step = Math.min(length, heat);
      s.x += (move[i].x / length) * step;
      s.y += (move[i].y / length) * step;
      keepIn(s);
    });
  }
  // Last, nobody stands on anybody or on a name
  for (let round = 0; round < 600; round += 1) {
    let moved = false;
    for (let i = 0; i < spots.length; i += 1) {
      for (let j = i + 1; j < spots.length; j += 1) {
        const [a, b] = [spots[i], spots[j]];
        const wide = Math.max(a.r + b.r + 10, NAME.width);
        const tall = a.r + b.r + NAME.height + 4;
        const [dx, dy] = [b.x - a.x, b.y - a.y];
        const [overX, overY] = [wide - Math.abs(dx), tall - Math.abs(dy)];
        if (overX <= 0 || overY <= 0) continue;
        moved = true;
        // Apart the shorter way; the other way now and then, for pairs stuck at an edge
        if (overX / wide < overY / tall !== (round > 150 && (round + i) % 5 === 0)) {
          const half = ((dx < 0 ? -1 : 1) * overX) / 2;
          a.x -= half;
          b.x += half;
        } else {
          const half = ((dy < 0 ? -1 : 1) * overY) / 2;
          a.y -= half;
          b.y += half;
        }
        keepIn(a);
        keepIn(b);
      }
    }
    if (!moved) break;
  }
  return spots;
}

/** A line between two circles, from rim to rim; `bow` bends it aside so a second line can be seen */
export function linePath(a: Spot, b: Spot, bow = 0): string {
  const length = Math.max(Math.hypot(b.x - a.x, b.y - a.y), 1);
  const [ux, uy] = [(b.x - a.x) / length, (b.y - a.y) / length];
  const from = [a.x + ux * a.r, a.y + uy * a.r];
  const to = [b.x - ux * b.r, b.y - uy * b.r];
  const n = (v: number) => v.toFixed(1);
  if (!bow) return `M${n(from[0])},${n(from[1])}L${n(to[0])},${n(to[1])}`;
  const middle = [(a.x + b.x) / 2 - uy * bow, (a.y + b.y) / 2 + ux * bow];
  return `M${n(from[0])},${n(from[1])}Q${n(middle[0])},${n(middle[1])} ${n(to[0])},${n(to[1])}`;
}

/** A round scrap of paper: a circle whose edge was torn, the same for the same person every time */
export function tornCircle(r: number, seed: number, rough = 1): string {
  const steps = Math.max(24, Math.round(r * 1.6));
  const points = Array.from({ length: steps }, (_, i) => {
    const turn = (i / steps) * Math.PI * 2;
    const noise = Math.sin((i + 1) * 12.9898 + seed * 4.1) * 43758.5453;
    const tear = (noise - Math.floor(noise) - 0.5) * 1.5 + Math.sin(turn * 3 + seed) * 0.6;
    const at = r + tear * rough;
    return `${(Math.cos(turn) * at).toFixed(1)},${(Math.sin(turn) * at).toFixed(1)}`;
  });
  return `M${points.join('L')}Z`;
}

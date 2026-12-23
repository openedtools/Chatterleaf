// Promises (a prototype): what the core gathers from the summaries (desktop/src-tauri/src/promises.rs),
// and which of them are done. The ticks are kept in the window's storage on this computer only: the
// library, the summaries and the other devices are not changed by them. A tick belongs to a
// meeting, the words and who they are for, so a summary written again asks again.

import { invoke } from '@tauri-apps/api/core';
import type { Met } from './peopleMap';

export type PromiseBy = { id: string | null; name: string };
export type Promised = { task: string; by: PromiseBy[]; due: string | null; at: number | null; meeting: Met };
type Someone = { id: string; name: string };
export type Promises = { promises: Promised[]; me: Someone | null };
export type Before = {
  people: Someone[];
  me: Someone | null;
  times: number;
  earlier: { meeting: Met; decisions: string[] }[];
  theirs: Promised[];
  yours: Promised[];
  topics: { topic: string; meetings: number }[];
};

export const allPromises = () => invoke<Promises>('promises_all');
export const beforeMeeting = (people: string[]) => invoke<Before>('before_meeting', { people });
export const beforeHref = (people: string[]) => `/promises/?view=before${people.length ? `&with=${people.map(encodeURIComponent).join(',')}` : ''}`;

// ===== Done =====

type Store = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;
export type Done = Record<string, string>;
export const DONE_KEY = 'chatterleaf:promises-done';
const local = (): Store | null => (typeof window === 'undefined' ? null : window.localStorage);

export const promiseKey = (p: Promised) =>
  [p.meeting.id, p.task.trim().toLowerCase(), ...p.by.map((b) => b.id ?? b.name.toLowerCase()).sort()].join('\u001f');

export function readDone(store = local()): Done {
  try {
    const found: unknown = JSON.parse(store?.getItem(DONE_KEY) ?? '{}');
    if (!found || typeof found !== 'object' || Array.isArray(found)) return {};
    return Object.fromEntries(Object.entries(found).filter(([, at]) => typeof at === 'string'));
  } catch {
    return {};
  }
}

/** What is done after a tick or its taking back; false when the storage refused it */
export function markDone(p: Promised, done: boolean, now = new Date(), store = local()): { done: Done; kept: boolean } {
  const next = readDone(store);
  if (done) next[promiseKey(p)] = now.toISOString();
  else delete next[promiseKey(p)];
  try {
    store?.setItem(DONE_KEY, JSON.stringify(next));
    return { done: next, kept: true };
  } catch {
    return { done: next, kept: false };
  }
}

// ===== What the page shows =====

export type Choice = { who: 'all' | 'me' | 'others'; days: number; done: boolean };
export type Group = { key: string; name: string; id: string | null; mine: boolean; promises: Promised[] };

export const names = (by: PromiseBy[]) => (by.length < 2 ? (by[0]?.name ?? '') : `${by.slice(0, -1).map((b) => b.name).join(', ')} and ${by[by.length - 1].name}`);

const isMine = (p: Promised, me: Someone | null) => !!me && p.by.some((b) => b.id === me.id);

/** The promises chosen, under who made them: yours first, then whoever has most. A meeting with
 *  no known day is always shown. */
export function groups(all: Promises, done: Done, choice: Choice, now = new Date()): Group[] {
  const since = choice.days > 0 ? now.getTime() - choice.days * 86_400_000 : null;
  const out = new Map<string, Group>();
  for (const p of all.promises) {
    const mine = isMine(p, all.me);
    if (choice.who !== 'all' && (choice.who === 'me') !== mine) continue;
    if (since !== null && p.meeting.created_at && Date.parse(p.meeting.created_at) < since) continue;
    if (!choice.done && done[promiseKey(p)]) continue;
    const key = p.by.map((b) => b.id ?? b.name.toLowerCase()).sort().join('\u001f');
    const g = out.get(key) ?? { key, name: names(p.by), id: p.by.length === 1 ? p.by[0].id : null, mine: mine && p.by.length === 1, promises: [] };
    g.promises.push(p);
    out.set(key, g);
  }
  return [...out.values()].sort((a, b) => Number(b.mine) - Number(a.mine) || b.promises.length - a.promises.length || a.name.localeCompare(b.name));
}

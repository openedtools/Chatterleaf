import { expect, test } from 'bun:test';
import { arrange, EVERYTHING, lineLabel, linePath, lineWidth, mapHeight, mapNotes, radius, tornCircle, whichOf, type PeopleMap } from '../../src/lib/peopleMap';

const met = (n: number) => Array.from({ length: n }, (_, i) => ({ id: `m${i}`, title: `Meeting ${i}`, created_at: null }));
const crowd = (n: number) => Array.from({ length: n }, (_, i) => ({ id: `p${i}`, name: `Guest ${i}`, meetings: n - i, folder_id: null }));
const everyoneMet = (n: number) => crowd(n).flatMap((a, i) => crowd(n).slice(i + 1).map((b) => ({ a: a.id, b: b.id, together: met(1), mentioned: [] })));

test('nobody is drawn over anybody else or outside the map', () => {
  for (const [n, W] of [[1, 420], [2, 420], [12, 420], [24, 420], [40, 420], [40, 700], [33, 1000]] as const) {
    const H = mapHeight(n, W);
    for (const lines of [[], everyoneMet(n), everyoneMet(n).filter((_, i) => i % 7 === 0)]) {
      const spots = arrange(crowd(n), lines, W, H);
      expect(spots.length).toBe(n);
      for (const s of spots) {
        expect(s.x - s.r).toBeGreaterThanOrEqual(0);
        expect(s.x + s.r).toBeLessThanOrEqual(W);
        expect(s.y - s.r).toBeGreaterThanOrEqual(0);
        expect(s.y + s.r).toBeLessThanOrEqual(H);
        for (const o of spots) if (o !== s) expect(Math.hypot(o.x - s.x, o.y - s.y)).toBeGreaterThan(s.r + o.r);
      }
    }
  }
});

test('the same people give the same picture, and those who meet stand nearer', () => {
  const people = crowd(6);
  const lines = [{ a: 'p0', b: 'p1', together: met(9), mentioned: [] }];
  const spots = arrange(people, lines, 700, 440);
  expect(arrange(people, lines, 700, 440)).toEqual(spots);
  const far = (a: number, b: number) => Math.hypot(spots[a].x - spots[b].x, spots[a].y - spots[b].y);
  expect(far(0, 1)).toBeLessThan(Math.max(...[2, 3, 4, 5].map((i) => far(0, i))));
});

test('more meetings make larger circles and thicker lines, within bounds', () => {
  expect(radius(1, 10)).toBeLessThan(radius(5, 10));
  expect(radius(10, 10)).toBe(30);
  expect(radius(0, 0)).toBe(12);
  expect(lineWidth(1)).toBeLessThan(lineWidth(4));
  expect(lineWidth(500)).toBe(8);
});

test('lines run from rim to rim, bowed when asked', () => {
  const a = { id: 'a', x: 0, y: 0, r: 10 };
  const b = { id: 'b', x: 100, y: 0, r: 20 };
  expect(linePath(a, b)).toBe('M10.0,0.0L80.0,0.0');
  expect(linePath(a, b, 24)).toBe('M10.0,0.0Q50.0,24.0 80.0,0.0');
  expect(linePath(a, { ...a, id: 'c' })).not.toContain('NaN');
  expect(tornCircle(20, 3)).toBe(tornCircle(20, 3));
});

test('days are whole days on this computer, and a half-typed one is no filter', () => {
  const w = whichOf({ ...EVERYTHING, from: '2026-11-03', to: '2026-11-03', folder: 'none' });
  expect(w.from).toBe(new Date(2026, 10, 3).toISOString());
  expect(w.to).toBe(new Date(2026, 10, 4).toISOString());
  expect(w.folder).toBe('none');
  expect(whichOf(EVERYTHING)).toEqual({ from: null, to: null, folder: null });
  expect(whichOf({ ...EVERYTHING, from: '0002-11-03' }).from).toBeNull();
});

test('the notes say what the map leaves out', () => {
  const none: PeopleMap = { people: [], lines: [], left_out: 0, apart: 0, meetings: 3, unnamed: 0, shared_names: 0, cut: false, owners: [], me: null };
  expect(mapNotes(none, 1)).toEqual([]);
  const all = mapNotes({ ...none, people: crowd(40), left_out: 8, apart: 1, unnamed: 1, shared_names: 1, cut: true, owners: [{ name: 'The treasurer', meetings: 2 }] }, 3);
  expect(all).toEqual([
    'These are the 40 people met most. 8 more people are left out.',
    '1 person has no one they met 3 times or more, so they are not shown.',
    '1 meeting has no named speakers.',
    '1 other mention could mean more than one person, so it is not drawn.',
    'There are too many lines to read them all for mentions, so the oldest meetings were left out of that.',
    'Summaries also give tasks to The treasurer, who is not in People.',
  ]);
  expect(lineLabel('together', 'Sam', 'Lou', 2)).toBe('Sam and Lou: 2 meetings together');
  expect(lineLabel('mentioned', 'Sam', 'Lou', 1)).toBe('Sam and Lou: one mentioned the other in 1 meeting');
});

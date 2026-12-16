import { describe, expect, test } from 'bun:test';
import { groupPeople, sortPeople } from '../../src/lib/peopleList';

const person = (id: string, name: string, meeting_count: number, last_meeting_at: string | null, folder_id: string | null = null) => ({ id, name, meeting_count, last_meeting_at, folder_id });
const people = [
  person('1', 'Priya', 2, '2026-11-02 14:05:07.000000+00:00', 'f2'),
  person('2', 'alex', 5, '2026-10-01T10:00:00Z', 'f1'),
  person('3', 'Sam', 2, '2026-11-02T15:00:00Z', 'gone'),
  person('4', 'Zoe', 0, null),
];
const names = (list: { name: string }[]) => list.map((p) => p.name);

describe('the People list (PY6)', () => {
  test('by name, by last meeting however the time was stored, by number of meetings', () => {
    expect(names(sortPeople(people, 'name'))).toEqual(['alex', 'Priya', 'Sam', 'Zoe']);
    expect(names(sortPeople(people, 'recent'))).toEqual(['Sam', 'Priya', 'alex', 'Zoe']);
    expect(names(sortPeople(people, 'most'))).toEqual(['alex', 'Priya', 'Sam', 'Zoe']);
  });
  test('grouped by folder: no empty groups, nobody lost', () => {
    const groups = groupPeople(sortPeople(people, 'name'), [{ id: 'f1', name: 'Garden' }, { id: 'f2', name: 'Work' }, { id: 'f3', name: 'Empty' }]);
    expect(groups.map((g) => [g.title, names(g.people)])).toEqual([['Garden', ['alex']], ['Work', ['Priya']], ['No folder', ['Sam', 'Zoe']]]);
  });
});

// Sorting and grouping the People list (plan PY6), the same way as the iPhone app.
import type { PersonSummary } from '@/types';

export const PEOPLE_ORDERS = [
  { id: 'name', label: 'Name' },
  { id: 'recent', label: 'Most recent' },
  { id: 'most', label: 'Most meetings' },
] as const;
export type PeopleOrder = (typeof PEOPLE_ORDERS)[number]['id'];

const when = (iso: string | null) => (iso ? Date.parse(iso) || 0 : 0);

export function sortPeople(people: PersonSummary[], order: PeopleOrder): PersonSummary[] {
  const byName = (a: PersonSummary, b: PersonSummary) =>
    a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: 'base' }) || (a.id < b.id ? -1 : 1);
  return [...people].sort((a, b) => {
    if (order === 'recent') return when(b.last_meeting_at) - when(a.last_meeting_at) || byName(a, b);
    if (order === 'most') return b.meeting_count - a.meeting_count || byName(a, b);
    return byName(a, b);
  });
}

export interface PeopleGroup {
  folderId: string | null;
  title: string;
  people: PersonSummary[];
}

/** By the folder each person is mostly met in, in the folders' own order; everyone else last. */
export function groupPeople(people: PersonSummary[], folders: { id: string; name: string }[]): PeopleGroup[] {
  const known = new Set(folders.map((f) => f.id));
  return [
    ...folders.map((f) => ({ folderId: f.id as string | null, title: f.name, people: people.filter((p) => p.folder_id === f.id) })),
    { folderId: null, title: 'No folder', people: people.filter((p) => !p.folder_id || !known.has(p.folder_id)) },
  ].filter((g) => g.people.length > 0);
}

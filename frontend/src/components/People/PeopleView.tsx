'use client';

import { PaperScrap, PaperStrip } from '@/components/HomePaper';
import React, { useCallback, useEffect, useMemo, useState } from 'react';
import { useRouter, useSearchParams } from 'next/navigation';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { AudioLines, Check, FolderTree, Merge, Network, Pencil, Search, Trash2, UserCheck, X } from 'lucide-react';
import { cn } from '@/lib/utils';
import { useSidebar } from '@/components/Sidebar/SidebarProvider';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import { Command, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList } from '@/components/ui/command';
import { ConfirmDialog } from '@/components/shared/ConfirmDialog';
import type { Person, PersonDetail, PersonLine, PersonSummary } from '@/types';
import { PersonDot } from '@/components/Drawn';
import { leafColour, personColour } from '@/lib/leaf';
import { PEOPLE_ORDERS, groupPeople, sortPeople, type PeopleOrder } from '@/lib/peopleList';
import { PersonLinksSections } from './PersonLinksSections';
import { PeopleMapView } from './PeopleMapView';

const LINE_LIMIT = 100;

function useDebounced<T>(value: T, ms: number): T {
  const [debounced, setDebounced] = useState(value);
  useEffect(() => {
    const timer = setTimeout(() => setDebounced(value), ms);
    return () => clearTimeout(timer);
  }, [value, ms]);
  return debounced;
}

function formatDate(iso: string | null | undefined): string {
  if (!iso) return '';
  const date = new Date(iso);
  return Number.isNaN(date.getTime())
    ? ''
    : date.toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' });
}

function formatClock(seconds: number | null | undefined): string {
  if (seconds == null) return '';
  const total = Math.floor(seconds);
  return `${Math.floor(total / 60).toString().padStart(2, '0')}:${(total % 60).toString().padStart(2, '0')}`;
}

const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? '' : 's'}`;

/** Bold the parts of `text` that match `query` (any script, case-insensitive). */
function Highlight({ text, query }: { text: string; query: string }) {
  const q = query.trim();
  if (!q) return <>{text}</>;
  const escaped = q.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const parts = text.split(new RegExp(`(${escaped})`, 'giu'));
  return (
    <>
      {parts.map((part, i) =>
        i % 2 === 1 ? (
          <mark key={i} className="bg-warning-tint rounded px-0.5">{part}</mark>
        ) : (
          <span key={i}>{part}</span>
        ),
      )}
    </>
  );
}

/** A choice kept between visits. Storage that cannot be read only loses the choice. */
function useKept<T extends string>(key: string, fallback: T, allowed: readonly T[]): [T, (v: T) => void] {
  const [value, setValue] = useState<T>(fallback);
  useEffect(() => {
    try {
      const saved = localStorage.getItem(key) as T | null;
      if (saved && allowed.includes(saved)) setValue(saved);
    } catch { /* the default stays */ }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);
  return [value, (v) => {
    setValue(v);
    try { localStorage.setItem(key, v); } catch { /* for this visit only */ }
  }];
}

const ORDERS = PEOPLE_ORDERS.map((o) => o.id);
const YES_NO = ['no', 'yes'] as const;

/** Everyone you have named, with a detail panel for the selected person. */
export function PeopleView() {
  const router = useRouter();
  const params = useSearchParams();
  const selectedId = params.get('id');
  const showMap = !selectedId && params.get('view') === 'map';
  const { setCurrentMeeting, folders } = useSidebar();
  const [order, setOrder] = useKept<PeopleOrder>('people-order', 'name', ORDERS);
  const [byFolder, setByFolder] = useKept<'no' | 'yes'>('people-by-folder', 'no', YES_NO);
  const [people, setPeople] = useState<PersonSummary[]>([]);
  const [isLoaded, setIsLoaded] = useState(false);
  const [filter, setFilter] = useState('');
  const debouncedFilter = useDebounced(filter, 200);

  const loadPeople = useCallback(async () => {
    try {
      setPeople(await invoke<PersonSummary[]>('api_list_people', { query: debouncedFilter.trim() || null }));
    } catch (error) {
      toast.error('Could not load people', { description: String(error) });
    } finally {
      setIsLoaded(true);
    }
  }, [debouncedFilter]);

  useEffect(() => {
    void loadPeople();
  }, [loadPeople]);

  const select = (id: string | null) => router.replace(id ? `/people?id=${encodeURIComponent(id)}` : '/people');
  const openMeeting = (meetingId: string, title: string) => {
    setCurrentMeeting({ id: meetingId, title });
    router.push(`/meeting-details?id=${meetingId}`);
  };

  // Colour never says it alone (PY2)
  const folderName = (id?: string | null) => folders.find((f) => f.id === id)?.name;
  const sorted = useMemo(() => sortPeople(people, order), [people, order]);
  const groups = byFolder === 'yes' ? groupPeople(sorted, folders) : [{ folderId: null, title: '', people: sorted }];

  return (
    <div className="flex h-screen min-w-0 bg-surface">
      {/* People list */}
      <div className="w-80 flex-shrink-0 border-r border-line bg-paper flex flex-col">
        <div className="relative p-4 border-b border-line">
          <PaperStrip height={96} />
          <div className="relative flex items-center justify-between gap-2">
            <h1 className="font-serif text-3xl text-ink">People</h1>
            <button
              onClick={() => router.replace('/people?view=map')}
              aria-pressed={showMap}
              className={cn(
                'px-2.5 py-1.5 rounded-md text-sm inline-flex items-center gap-1.5 border border-line-strong',
                showMap ? 'bg-accent-tint text-accent-strong' : 'text-ink-muted hover:text-accent-strong hover:bg-accent-tint',
              )}
            >
              <Network className="w-4 h-4" aria-hidden="true" />
              Map
            </button>
          </div>
          <div className="relative mt-3">
            <Search className="absolute left-2.5 top-2.5 h-4 w-4 text-ink-muted" />
            <input
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
              placeholder="Search by name…"
              className="w-full pl-8 pr-3 py-2 text-sm border border-line rounded-md focus:outline-none focus:ring-2 focus:ring-accent"
            />
          </div>
          <div className="mt-3 flex items-center justify-between gap-3 text-sm text-ink-muted">
            <label className="inline-flex items-center gap-1.5">
              Sort by
              <select value={order} onChange={(e) => setOrder(e.target.value as PeopleOrder)} className="rounded-md border border-line bg-paper px-1.5 py-1 text-sm text-ink">
                {PEOPLE_ORDERS.map((o) => <option key={o.id} value={o.id}>{o.label}</option>)}
              </select>
            </label>
            <button
              type="button"
              onClick={() => setByFolder(byFolder === 'yes' ? 'no' : 'yes')}
              aria-pressed={byFolder === 'yes'}
              className={cn(
                'inline-flex items-center gap-1.5 rounded-md px-2 py-1',
                byFolder === 'yes' ? 'bg-accent-tint text-accent-strong' : 'hover:bg-accent-tint hover:text-accent-strong',
              )}
            >
              <FolderTree className="h-4 w-4" aria-hidden="true" />
              By folder
            </button>
          </div>
        </div>
        <div className="flex-1 overflow-y-auto">
          {isLoaded && people.length === 0 && (
            <div className="flex flex-col items-center gap-3 p-6 text-center text-sm text-ink-muted">
              {!filter.trim() && <PaperScrap width={160} />}
              <p>
                {filter.trim()
                  ? 'No one matches that name.'
                  : 'No one here yet. Open a meeting, click a speaker label and give them a name; they will show up here.'}
              </p>
            </div>
          )}
          {groups.map((group) => (
          <section key={group.folderId ?? 'none'} aria-label={group.title || undefined}>
          {group.title && (
            <h2 className="sticky top-0 z-10 flex items-center gap-2 border-b border-line bg-surface px-4 py-1.5 font-sans text-xs font-semibold text-ink-muted">
              <span aria-hidden="true" className="h-2.5 w-2.5 rounded-full" style={{ backgroundColor: `rgb(var(${leafColour(group.folderId, folders)}))` }} />
              <span className="truncate">{group.title}</span>
              <span className="ml-auto font-normal">{group.people.length}</span>
            </h2>
          )}
          {group.people.map((person) => (
            <button
              key={person.id}
              onClick={() => select(person.id)}
              className={cn(
                'w-full text-left px-4 py-2.5 border-b border-line hover:bg-surface-hover transition-colors flex items-center gap-3',
                person.id === selectedId && 'bg-accent-tint hover:bg-accent-tint',
              )}
            >
              <PersonDot name={person.name} token={personColour(person.folder_id, folders)} />
              <span className="min-w-0 flex-1">
                <span className="block font-medium text-ink truncate">{person.name}</span>
                <span className="block text-xs text-ink-muted mt-0.5 truncate">
                  {person.meeting_count === 0
                    ? 'Not in any meeting yet'
                    : `${plural(person.meeting_count, 'meeting')} · last ${formatDate(person.last_meeting_at)}`}
                  {byFolder === 'no' && folderName(person.folder_id) && ` · ${folderName(person.folder_id)}`}
                </span>
              </span>
            </button>
          ))}
          </section>
          ))}
        </div>
      </div>

      {/* Detail */}
      <div className="flex-1 min-w-0 overflow-y-auto">
        {showMap ? (
          <PeopleMapView onOpenPerson={(id) => select(id)} onOpenMeeting={openMeeting} />
        ) : selectedId ? (
          <PersonPanel
            key={selectedId}
            personId={selectedId}
            allPeople={people}
            onChanged={loadPeople}
            onSelect={select}
          />
        ) : (
          <div className="h-full flex flex-col items-center justify-center text-center text-ink-muted px-6">
            <PaperScrap width={200} className="mb-4" />
            <p className="font-medium text-ink-muted">Select a person</p>
            <p className="text-sm mt-1 max-w-sm">
              See every meeting you have had with them, search what they said, and keep notes.
            </p>
          </div>
        )}
      </div>
    </div>
  );
}

function PersonPanel({
  personId,
  allPeople,
  onChanged,
  onSelect,
}: {
  personId: string;
  allPeople: PersonSummary[];
  onChanged: () => Promise<void>;
  onSelect: (id: string | null) => void;
}) {
  const router = useRouter();
  const { setCurrentMeeting, folders } = useSidebar();
  const [detail, setDetail] = useState<PersonDetail | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);

  const [isRenaming, setIsRenaming] = useState(false);
  const [nameDraft, setNameDraft] = useState('');

  const [notes, setNotes] = useState('');
  const [savedNotes, setSavedNotes] = useState('');
  const [notesState, setNotesState] = useState<'idle' | 'saving' | 'saved'>('idle');

  const [lineQuery, setLineQuery] = useState('');
  const debouncedLineQuery = useDebounced(lineQuery, 250);
  const [lines, setLines] = useState<PersonLine[]>([]);

  const [mergeOpen, setMergeOpen] = useState(false);
  const [confirm, setConfirm] = useState<{ kind: 'merge'; target: PersonSummary } | { kind: 'delete' } | { kind: 'forget' } | null>(null);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const loaded = await invoke<PersonDetail>('api_get_person', { personId });
        if (cancelled) return;
        setDetail(loaded);
        setNotes(loaded.person.notes ?? '');
        setSavedNotes(loaded.person.notes ?? '');
      } catch (error) {
        if (!cancelled) setLoadError(String(error));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [personId]);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const found = await invoke<PersonLine[]>('api_get_person_lines', {
          personId,
          query: debouncedLineQuery.trim() || null,
          limit: LINE_LIMIT,
        });
        if (!cancelled) setLines(found);
      } catch (error) {
        console.error('Failed to load lines:', error);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [personId, debouncedLineQuery]);

  const toggleMe = async () => {
    if (!detail) return;
    const me = !detail.person.is_me;
    try {
      await invoke('api_set_me', { personId: me ? personId : null });
      setDetail({ ...detail, person: { ...detail.person, is_me: me } });
    } catch (error) {
      toast.error('Could not save', { description: String(error) });
    }
  };

  const openMeeting = (meetingId: string, title: string) => {
    setCurrentMeeting({ id: meetingId, title });
    router.push(`/meeting-details?id=${meetingId}`);
  };

  const saveName = async () => {
    const name = nameDraft.trim();
    if (!detail || !name || name === detail.person.name) {
      setIsRenaming(false);
      return;
    }
    try {
      const person = await invoke<Person>('api_rename_person', { personId, name });
      setDetail({ ...detail, person });
      setIsRenaming(false);
      await onChanged();
    } catch (error) {
      toast.error('Could not rename', { description: String(error) });
    }
  };

  const saveNotes = async () => {
    if (notes === savedNotes) return;
    setNotesState('saving');
    try {
      const person = await invoke<Person>('api_update_person_notes', { personId, notes: notes.trim() || null });
      setSavedNotes(person.notes ?? '');
      setNotes(person.notes ?? '');
      setNotesState('saved');
    } catch (error) {
      setNotesState('idle');
      toast.error('Could not save notes', { description: String(error) });
    }
  };

  const doMerge = async (target: PersonSummary) => {
    setConfirm(null);
    try {
      await invoke<Person>('api_merge_people', { fromId: personId, intoId: target.id });
      toast.success(`Merged into ${target.name}`);
      await onChanged();
      onSelect(target.id);
    } catch (error) {
      toast.error('Could not merge', { description: String(error) });
    }
  };

  const doForgetVoice = async () => {
    setConfirm(null);
    try {
      await invoke<number>('api_forget_person_voice', { personId });
      setDetail((current) => (current ? { ...current, voice_meetings: 0 } : current));
      toast.success('Voice forgotten');
    } catch (error) {
      toast.error('Could not forget this voice', { description: String(error) });
    }
  };

  const doDelete = async () => {
    setConfirm(null);
    try {
      await invoke<boolean>('api_delete_person', { personId });
      await onChanged();
      onSelect(null);
    } catch (error) {
      toast.error('Could not remove this person', { description: String(error) });
    }
  };

  if (loadError) {
    return <p className="p-6 text-sm text-danger">{loadError}</p>;
  }
  if (!detail) {
    return <p className="p-6 text-sm text-ink-muted">Loading…</p>;
  }

  const { person, meetings } = detail;
  const others = allPeople.filter((p) => p.id !== personId);

  return (
    <div className="max-w-3xl mx-auto p-6 space-y-6">
      {/* Name and actions */}
      <div className="flex items-start gap-3">
        <PersonDot name={person.name} token={personColour(allPeople.find((p) => p.id === personId)?.folder_id, folders)} size={44} />
        <div className="flex-1 min-w-0">
          {isRenaming ? (
            <input
              autoFocus
              value={nameDraft}
              maxLength={120}
              onChange={(e) => setNameDraft(e.target.value)}
              onBlur={() => void saveName()}
              onKeyDown={(e) => {
                if (e.key === 'Enter') void saveName();
                if (e.key === 'Escape') setIsRenaming(false);
              }}
              aria-label="Person name"
              className="w-full text-2xl font-semibold text-ink border-b-2 border-accent bg-transparent focus:outline-none"
            />
          ) : (
            <h2 className="text-2xl font-semibold text-ink truncate">{person.name}</h2>
          )}
          <p className="text-sm text-ink-muted mt-1">
            {meetings.length === 0
              ? 'Not in any meeting yet'
              : `${plural(meetings.length, 'meeting')} · ${plural(meetings.reduce((n, m) => n + m.line_count, 0), 'line')} spoken`}
          </p>
        </div>
        <div className="flex items-center gap-1 flex-shrink-0">
          <button
            onClick={() => void toggleMe()}
            aria-pressed={!!person.is_me}
            className={cn(
              'px-2 py-1.5 rounded-md text-xs font-medium inline-flex items-center gap-1 hover:bg-accent-tint',
              person.is_me ? 'text-accent-strong bg-accent-tint' : 'text-ink-muted hover:text-accent-strong',
            )}
            title={person.is_me ? 'This is you. The people map can hide you.' : 'Mark this person as yourself, so the people map can hide you'}
          >
            <UserCheck className="w-4 h-4" aria-hidden="true" />
            This is me
          </button>
          <button
            onClick={() => {
              setNameDraft(person.name);
              setIsRenaming(true);
            }}
            className="p-2 rounded-md text-ink-muted hover:text-accent-strong hover:bg-accent-tint"
            aria-label="Rename person"
            title="Rename"
          >
            <Pencil className="w-4 h-4" />
          </button>
          <Popover open={mergeOpen} onOpenChange={setMergeOpen}>
            <PopoverTrigger asChild>
              <button
                disabled={others.length === 0}
                className="p-2 rounded-md text-ink-muted hover:text-accent-strong hover:bg-accent-tint disabled:opacity-40 disabled:hover:bg-transparent disabled:hover:text-ink-muted"
                aria-label="Merge into another person"
                title={others.length === 0 ? 'Nobody else to merge with' : 'Merge into another person'}
              >
                <Merge className="w-4 h-4" />
              </button>
            </PopoverTrigger>
            <PopoverContent align="end" className="w-64 p-0">
              <Command>
                <CommandInput placeholder="Merge into…" />
                <CommandList>
                  <CommandEmpty>No match</CommandEmpty>
                  <CommandGroup heading={`Credit ${person.name}'s meetings to`}>
                    {others.map((p) => (
                      <CommandItem
                        key={p.id}
                        value={p.name}
                        onSelect={() => {
                          setMergeOpen(false);
                          setConfirm({ kind: 'merge', target: p });
                        }}
                      >
                        <span className="truncate">{p.name}</span>
                      </CommandItem>
                    ))}
                  </CommandGroup>
                </CommandList>
              </Command>
            </PopoverContent>
          </Popover>
          <button
            onClick={() => setConfirm({ kind: 'delete' })}
            className="p-2 rounded-md text-ink-muted hover:text-danger hover:bg-danger-tint"
            aria-label="Remove person"
            title="Remove from people"
          >
            <Trash2 className="w-4 h-4" />
          </button>
        </div>
      </div>

      {/* Notes */}
      <section className="bg-paper border border-line rounded-lg p-4">
        <div className="flex items-center justify-between mb-2">
          <h3 className="text-sm font-semibold text-ink">Notes</h3>
          <span className="text-xs text-ink-muted h-4">
            {notesState === 'saving' && 'Saving…'}
            {notesState === 'saved' && (
              <span className="inline-flex items-center text-success">
                <Check className="w-3 h-3 mr-1" />
                Saved
              </span>
            )}
          </span>
        </div>
        <textarea
          value={notes}
          onChange={(e) => {
            setNotes(e.target.value);
            setNotesState('idle');
          }}
          onBlur={() => void saveNotes()}
          placeholder="Role, organization, how to reach them, anything worth remembering…"
          aria-label="Notes"
          className="w-full min-h-[90px] px-3 py-2 text-sm border border-line rounded-md focus:outline-none focus:ring-2 focus:ring-accent resize-y"
        />
      </section>

      {/* Voice memory */}
      <section className="bg-paper border border-line rounded-lg p-4">
        <div className="flex items-start gap-3">
          <AudioLines className="w-4 h-4 mt-0.5 text-ink-muted flex-shrink-0" />
          <div className="flex-1 min-w-0">
            <h3 className="text-sm font-semibold text-ink">Voice memory</h3>
            <p className="text-sm text-ink-muted mt-0.5" data-testid="voice-memory-status">
              {detail.voice_meetings > 0
                ? `Remembered from ${plural(detail.voice_meetings, 'meeting')}, so ${person.name} can be suggested in future meetings. Stored only on this computer.`
                : `No voice remembered yet. When you name ${person.name} in a meeting whose speakers were detected automatically, their voice is remembered.`}
            </p>
          </div>
          {detail.voice_meetings > 0 && (
            <button
              onClick={() => setConfirm({ kind: 'forget' })}
              className="flex-shrink-0 px-3 py-1.5 text-xs font-medium text-danger hover:bg-danger-tint border border-danger/40 rounded-md"
            >
              Forget voice
            </button>
          )}
        </div>
      </section>

      {/* Meetings */}
      <section className="bg-paper border border-line rounded-lg">
        <h3 className="text-sm font-semibold text-ink px-4 pt-4 pb-2">Meetings</h3>
        {meetings.length === 0 ? (
          <p className="px-4 pb-4 text-sm text-ink-muted">
            Open a meeting and click a speaker label to link {person.name} to it.
          </p>
        ) : (
          <ul>
            {meetings.map((m) => (
              <li key={m.meeting_id}>
                <button
                  onClick={() => openMeeting(m.meeting_id, m.title)}
                  className="w-full text-left px-4 py-2.5 hover:bg-surface-hover border-t border-line flex items-baseline gap-3"
                >
                  <span className="flex-1 min-w-0 truncate text-sm font-medium text-ink">{m.title}</span>
                  <span className="text-xs text-ink-muted flex-shrink-0">
                    {formatDate(m.created_at)} · {plural(m.line_count, 'line')}
                  </span>
                </button>
              </li>
            ))}
          </ul>
        )}
      </section>

      {/* Who they meet with, what they committed to, where they were mentioned (Phase G) */}
      <PersonLinksSections personId={personId} name={person.name} onOpenPerson={onSelect} onOpenMeeting={openMeeting} />

      {/* What they said */}
      <section className="bg-paper border border-line rounded-lg p-4">
        <h3 className="text-sm font-semibold text-ink mb-2">What {person.name} said</h3>
        <div className="relative mb-3">
          <Search className="absolute left-2.5 top-2.5 h-4 w-4 text-ink-muted" />
          <input
            value={lineQuery}
            onChange={(e) => setLineQuery(e.target.value)}
            placeholder="Search their lines across all meetings…"
            aria-label="Search what they said"
            className="w-full pl-8 pr-8 py-2 text-sm border border-line rounded-md focus:outline-none focus:ring-2 focus:ring-accent"
          />
          {lineQuery && (
            <button
              onClick={() => setLineQuery('')}
              className="absolute right-2 top-2 text-ink-muted hover:text-ink-muted"
              aria-label="Clear search"
            >
              <X className="h-4 w-4" />
            </button>
          )}
        </div>
        {lines.length === 0 ? (
          <p className="text-sm text-ink-muted">
            {debouncedLineQuery.trim() ? 'Nothing matches.' : 'No spoken lines yet.'}
          </p>
        ) : (
          <ul className="divide-y divide-line">
            {lines.map((line) => (
              <li key={line.transcript_id}>
                <button
                  onClick={() => openMeeting(line.meeting_id, line.meeting_title)}
                  className="w-full text-left py-2.5 hover:bg-surface-hover rounded"
                >
                  <div className="text-xs text-ink-muted mb-0.5">
                    {line.meeting_title} · {formatDate(line.meeting_created_at)}
                    {line.audio_start_time != null && ` · [${formatClock(line.audio_start_time)}]`}
                  </div>
                  <div className="text-sm text-ink">
                    <Highlight text={line.text} query={debouncedLineQuery} />
                  </div>
                </button>
              </li>
            ))}
          </ul>
        )}
        {lines.length >= LINE_LIMIT && (
          <p className="text-xs text-ink-muted mt-2">Showing the first {LINE_LIMIT} matches. Narrow the search to see others.</p>
        )}
      </section>

      {confirm?.kind === 'merge' && (
        <ConfirmDialog
          title="Merge people"
          body={`Credit all of ${person.name}'s meetings and notes to ${confirm.target.name}, and remove ${person.name} from your people? This cannot be undone.`}
          confirmLabel="Merge"
          onConfirm={() => void doMerge(confirm.target)}
          onClose={() => setConfirm(null)}
        />
      )}
      {confirm?.kind === 'forget' && (
        <ConfirmDialog
          title="Forget voice"
          body={`Erase the remembered voice of ${person.name}? They stay in your people and meetings; they just will not be suggested automatically any more.`}
          confirmLabel="Forget"
          destructive
          onConfirm={() => void doForgetVoice()}
          onClose={() => setConfirm(null)}
        />
      )}
      {confirm?.kind === 'delete' && (
        <ConfirmDialog
          title="Remove person"
          body={`Remove ${person.name} from your people? Their speaker labels go back to "Speaker N"; no transcripts or meetings are deleted.`}
          confirmLabel="Remove"
          destructive
          onConfirm={() => void doDelete()}
          onClose={() => setConfirm(null)}
        />
      )}
    </div>
  );
}

// Summaries being changed by hand and not saved yet, by meeting: leaving the meeting, closing the
// window or quitting never loses the words. Kept in the window's storage on this computer until
// they are saved or discarded, and gone with the meeting.

type Kept = Record<string, { text: string; draft: string }>;
type Store = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;

export const DRAFTS_KEY = 'chatterleaf:summary-drafts';
const local = (): Store | null => (typeof window === 'undefined' ? null : window.localStorage);
/** What was typed last, also when the storage refuses it */
let kept: Kept | null = null;

function read(store: Store | null): Kept {
  if (kept) return kept;
  kept = {};
  try {
    const found: unknown = JSON.parse(store?.getItem(DRAFTS_KEY) ?? '{}');
    for (const [id, d] of Object.entries(found ?? {})) {
      if (typeof d?.text === 'string' && typeof d?.draft === 'string') kept[id] = { text: d.text, draft: d.draft };
    }
  } catch {
    // Unreadable: nothing was kept
  }
  return kept;
}

function write(next: Kept, store: Store | null) {
  kept = next;
  try {
    if (Object.keys(next).length) store?.setItem(DRAFTS_KEY, JSON.stringify(next));
    else store?.removeItem(DRAFTS_KEY);
  } catch {
    // Kept until the app closes
  }
}

/** The words being changed, as long as the summary underneath is still the same */
export function summaryDraft(meetingId: string, text: string | null, store = local()): string | null {
  const one = read(store)[meetingId];
  return one && one.text === text ? one.draft : null;
}

/** Keeps the changed words; `draft` the same as `text`, or null, forgets them */
export function keepSummaryDraft(meetingId: string, text: string, draft: string | null, store = local()): void {
  const { [meetingId]: had, ...rest } = read(store);
  if (draft === null || draft === text) {
    if (had) write(rest, store);
  } else {
    write({ ...rest, [meetingId]: { text, draft } }, store);
  }
}

/** Forgets the words of meetings no longer in the library */
export function dropDraftsExcept(meetingIds: string[], store = local()): void {
  const now = read(store);
  const here = new Set(meetingIds);
  const left = Object.entries(now).filter(([id]) => here.has(id));
  if (left.length !== Object.keys(now).length) write(Object.fromEntries(left), store);
}

/** For tests: as after the app was closed and opened */
export function reopened(): void {
  kept = null;
}

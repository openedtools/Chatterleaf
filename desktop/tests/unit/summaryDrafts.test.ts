import { beforeEach, expect, test } from 'bun:test';
import { DRAFTS_KEY, dropDraftsExcept, keepSummaryDraft, reopened, summaryDraft } from '../../src/lib/summaryDrafts';

let kept: Map<string, string>;
const store = {
  getItem: (k: string) => kept.get(k) ?? null,
  setItem: (k: string, v: string) => void kept.set(k, v),
  removeItem: (k: string) => void kept.delete(k),
};
beforeEach(() => {
  kept = new Map();
  reopened();
});

test('changed words are there after the app is opened again, until saved or discarded', () => {
  keepSummaryDraft('pond', 'Old words', 'New words', store);
  reopened();
  expect(summaryDraft('pond', 'Old words', store)).toBe('New words');
  expect(summaryDraft('pond', 'Written again since', store)).toBeNull();
  keepSummaryDraft('pond', 'Old words', null, store);
  expect(summaryDraft('pond', 'Old words', store)).toBeNull();
  expect(kept.has(DRAFTS_KEY)).toBe(false);
});

test('the words go with their meeting, and nothing unreadable is a problem', () => {
  keepSummaryDraft('pond', 'a', 'b', store);
  keepSummaryDraft('heron', 'c', 'd', store);
  dropDraftsExcept(['heron'], store);
  reopened();
  expect(summaryDraft('pond', 'a', store)).toBeNull();
  expect(summaryDraft('heron', 'c', store)).toBe('d');
  kept.set(DRAFTS_KEY, '{"pond":7,"x":null');
  reopened();
  expect(summaryDraft('pond', 'a', store)).toBeNull();
});

test('a storage that refuses still keeps the words until the app closes', () => {
  const full = { ...store, setItem: () => { throw new Error('full'); } };
  keepSummaryDraft('pond', 'a', 'b', full);
  expect(summaryDraft('pond', 'a', full)).toBe('b');
});

import { expect, test } from 'bun:test';
import { clampShare, DEFAULT_SHARE, keepShare, LEAST_SHARE, MOST_SHARE, readShare, shareAt, shareForKey, SHARE_KEY } from '../../src/lib/divider';

const store = () => {
  const m = new Map<string, string>();
  return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v), m };
};

test('the share stays between its bounds and a broken value reads as the default', () => {
  expect(clampShare(10)).toBe(LEAST_SHARE);
  expect(clampShare(99)).toBe(MOST_SHARE);
  expect(clampShare(Number.NaN)).toBe(DEFAULT_SHARE);
  const s = store();
  expect(readShare(s)).toBe(DEFAULT_SHARE);
  s.m.set(SHARE_KEY, 'wide');
  expect(readShare(s)).toBe(DEFAULT_SHARE);
  keepShare(64.4, s);
  expect(readShare(s)).toBe(64);
});

test('the pointer and the keys move it', () => {
  expect(shareAt(550, 100, 1000)).toBe(45);
  expect(shareAt(100, 100, 1000)).toBe(LEAST_SHARE);
  expect(shareAt(5, 0, 0)).toBe(DEFAULT_SHARE);
  expect(shareForKey(50, 'ArrowLeft')).toBe(45);
  expect(shareForKey(74, 'ArrowRight')).toBe(MOST_SHARE);
  expect(shareForKey(50, 'Home')).toBe(LEAST_SHARE);
  expect(shareForKey(50, 'a')).toBeNull();
});

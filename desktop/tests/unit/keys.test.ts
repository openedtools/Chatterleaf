import { describe, expect, test } from 'bun:test';
import { isFindKey, longEnough } from '../../src/lib/keys';

const press = (o: Partial<KeyboardEvent>) => ({ key: 'f', metaKey: false, ctrlKey: false, altKey: false, shiftKey: false, ...o }) as KeyboardEvent;

describe('the find key', () => {
  test('on a Mac only Command and F, so Control and F still moves along a line in a text field', () => {
    expect(isFindKey(press({ metaKey: true }), true)).toBe(true);
    expect(isFindKey(press({ key: 'F', metaKey: true }), true)).toBe(true);
    expect(isFindKey(press({ ctrlKey: true }), true)).toBe(false);
    expect(isFindKey(press({ metaKey: true, altKey: true }), true)).toBe(false);
  });

  test('elsewhere Control and F', () => {
    expect(isFindKey(press({ ctrlKey: true }), false)).toBe(true);
    expect(isFindKey(press({ metaKey: true }), false)).toBe(false);
    expect(isFindKey(press({ key: 'g', ctrlKey: true }), false)).toBe(false);
  });
});

describe('searching starts', () => {
  test('at two characters, or one in a script written without spaces', () => {
    expect(longEnough('')).toBe(false);
    expect(longEnough(' a ')).toBe(false);
    expect(longEnough('é')).toBe(false);
    expect(longEnough('ab')).toBe(true);
    expect(longEnough('池')).toBe(true);
    expect(longEnough('한')).toBe(true);
    expect(longEnough('の')).toBe(true);
  });
});

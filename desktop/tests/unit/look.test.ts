import { describe, expect, test } from 'bun:test';
import { attributes, BOOT, MOTION_KEY, pick, readLook, TEXT_KEY, THEME_KEY, THEMES } from '../../src/lib/look';

const store = (values: Record<string, string>) => ({ getItem: (k: string) => values[k] ?? null });

describe('look', () => {
  test('stored choices are read, unknown ones fall back', () => {
    expect(readLook(store({}))).toEqual({ theme: 'system', text: 'normal', motion: 'system' });
    expect(readLook(store({ [THEME_KEY]: 'dark', [TEXT_KEY]: 'large', [MOTION_KEY]: 'reduce' }))).toEqual({ theme: 'dark', text: 'large', motion: 'reduce' });
    expect(readLook(store({ [THEME_KEY]: 'purple', [TEXT_KEY]: '40px' }))).toEqual({ theme: 'system', text: 'normal', motion: 'system' });
    expect(readLook(null).theme).toBe('system');
    expect(readLook({ getItem: () => { throw new Error('refused'); } }).theme).toBe('system');
    expect(pick('light', THEMES, 'system')).toBe('light');
  });

  test('the defaults put nothing on the page', () => {
    expect(attributes({ theme: 'system', text: 'normal', motion: 'system' })).toEqual({ 'data-theme': null, 'data-text-size': null, 'data-motion': null });
    expect(attributes({ theme: 'light', text: 'larger', motion: 'reduce' })).toEqual({ 'data-theme': 'light', 'data-text-size': 'larger', 'data-motion': 'reduce' });
  });

  test('the boot script sets the same attributes before the first paint', () => {
    const set: Record<string, string> = {};
    const fake = { localStorage: store({ [THEME_KEY]: 'dark', [TEXT_KEY]: 'larger', [MOTION_KEY]: 'reduce' }), document: { documentElement: { setAttribute: (k: string, v: string) => (set[k] = v) } } };
    new Function('localStorage', 'document', BOOT)(fake.localStorage, fake.document);
    expect(set).toEqual({ 'data-theme': 'dark', 'data-text-size': 'larger', 'data-motion': 'reduce' });
    const none: Record<string, string> = {};
    new Function('localStorage', 'document', BOOT)(store({ [THEME_KEY]: 'x<script>' }), { documentElement: { setAttribute: (k: string, v: string) => (none[k] = v) } });
    expect(none).toEqual({});
  });
});
